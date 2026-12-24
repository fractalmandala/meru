//! 原生 `macOS` `WKWebView` 宿主，用于承载 Meru 的设计画布表面。
//!
//! - 通过 [`WKUserContentController`] 注册名为 `meruSurface` 的脚本消息处理器，将前端
//!   `window.webkit.messageHandlers.meruSurface.postMessage(...)` 发来的 JSON 字符串转发给 Rust。
//!   The canvas window (sprint 005) uses the same host with the handler `meruCanvas`
//!   ([`DesignWebView::with_handler`]) and fills its whole window ([`DesignWebView::fill`]).
//! - [`MeruScriptMessageHandler`] 只持有回调状态的共享指针，不持有 `WKWebView` 或 [`DesignWebView`]，
//!   避免引用环。
//! - [`DesignWebView::drop`] 会立即使回调失效，并确保在主线程上注销消息处理器、停止加载并将视图
//!   从父视图移除。

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use cpui_render::Rect;
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Bool, NSObject};
use objc2::{AnyThread, class, define_class, msg_send, sel};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use winit::window::Window;

use super::files::{ns_string, rust_string};

/// 注册到 `WKUserContentController` 的消息处理器名称。
const HANDLER_NAME: &str = "meruSurface";

/// The `NSWindow` identifier of the canvas window: menu code that must treat that window apart
/// asks [`is_canvas_window`].
const CANVAS_WINDOW_ID: &str = "dev.fractaldesign.meru.canvas";

/// Who posted a script message: whether it was the page's main frame, and that frame's security
/// origin as `protocol://host[:port]` (empty for an opaque origin or a missing frame).
///
/// The canvas window accepts a message only from the frame that it expects (see
/// `crate::app::canvas::accepts`); the Design surface (`meruSurface`) does not look at it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptFrame {
    /// `WKFrameInfo.isMainFrame`.
    pub main_frame: bool,
    /// `WKFrameInfo.securityOrigin`, as `protocol://host[:port]`.
    pub origin: String,
}

/// 从 `WebView` 发往 Rust 的消息回调类型。
type MessageCallback = Box<dyn Fn(String, ScriptFrame) + Send + 'static>;

/// [`DesignWebView`] 与 [`MeruScriptMessageHandler`] 共享的回调状态。
struct CallbackState {
    /// 宿主是否已开始销毁；置为 `true` 后，任何迟到的脚本消息都会被直接忽略。
    closed: AtomicBool,
    /// 注册的 Rust 回调；调用期间会临时取出，避免在锁内重入。
    callback: Mutex<Option<MessageCallback>>,
}

/// [`MeruScriptMessageHandler`] 的实例变量。
struct HandlerIvars {
    state: Arc<CallbackState>,
}

define_class!(
    // SAFETY:
    // - 父类 `NSObject` 没有额外的子类化要求。
    // - `MeruScriptMessageHandler` 没有手动实现 `Drop`，`HandlerIvars` 会在 `dealloc` 中正常释放。
    #[unsafe(super(NSObject))]
    #[name = "MeruScriptMessageHandler"]
    #[ivars = HandlerIvars]
    struct MeruScriptMessageHandler;

    impl MeruScriptMessageHandler {
        /// 接收来自 `WKUserContentController` 的脚本消息。
        #[unsafe(method(userContentController:didReceiveScriptMessage:))]
        fn did_receive_script_message(
            &self,
            _controller: &AnyObject,
            message: &AnyObject,
        ) {
            handle_script_message(&objc2::DefinedClass::ivars(self).state, message);
        }
    }
);

impl MeruScriptMessageHandler {
    /// 创建只持有 `state` 的消息处理器实例。
    fn new(state: Arc<CallbackState>) -> Retained<Self> {
        let this = Self::alloc().set_ivars(HandlerIvars { state });
        // SAFETY: `this` 是刚分配且已设置 ivars 的 `MeruScriptMessageHandler`，调用父类 `NSObject`
        // 的指定初始化方法 `init` 完成初始化。
        unsafe { msg_send![super(this), init] }
    }
}

/// 原生 `WKWebView` 宿主，默认隐藏并挂载在 `winit` 窗口的内容视图上。
pub struct DesignWebView {
    webview: Option<Retained<AnyObject>>,
    controller: Option<Retained<AnyObject>>,
    handler: Option<Retained<MeruScriptMessageHandler>>,
    state: Arc<CallbackState>,
    /// The script message handler name (`meruSurface` or `meruCanvas`).
    handler_name: &'static str,
    visible: bool,
    last_rect: Option<CGRect>,
    last_url: Option<String>,
}

impl DesignWebView {
    /// 在 `window` 的内容视图上创建默认隐藏的 `WKWebView`，并将 `meruSurface` 脚本消息转发给 `on_message`。
    ///
    /// 只能在主线程调用；窗口不是 `AppKit` 窗口或 `WebKit` 不可用时返回 `None`。
    pub fn new(window: &Window, on_message: impl Fn(String) + Send + 'static) -> Option<Self> {
        Self::with_handler(window, HANDLER_NAME, move |text, _| on_message(text))
    }

    /// Like [`Self::new`], with the script message handler `handler_name`
    /// (`window.webkit.messageHandlers.<handler_name>`), and with the frame that posted each
    /// message ([`ScriptFrame`]).
    ///
    /// `WebKit` gives a handler to every frame of the page, `<iframe>`s too, and has no way to
    /// give it to the main frame only, so `on_message` must check the frame itself.
    ///
    /// Main thread only; `None` when the window is not an `AppKit` window or `WebKit` is missing.
    pub fn with_handler(
        window: &Window,
        handler_name: &'static str,
        on_message: impl Fn(String, ScriptFrame) + Send + 'static,
    ) -> Option<Self> {
        let content_view = super::ns_view(window)?;
        ensure_webkit_loaded();

        let config_cls = AnyClass::get(c"WKWebViewConfiguration")?;
        let controller_cls = AnyClass::get(c"WKUserContentController")?;
        let webview_cls = AnyClass::get(c"WKWebView")?;
        let handler_ns = ns_string(handler_name)?;

        let state = Arc::new(CallbackState {
            closed: AtomicBool::new(false),
            callback: Mutex::new(Some(Box::new(on_message))),
        });
        let handler = MeruScriptMessageHandler::new(Arc::clone(&state));

        // SAFETY: 本函数在主线程上调用，所有使用的类与选择子均为 `WebKit`/`AppKit` 公开 API。
        // `alloc` + `init*` 返回 +1 所有权，由 `Retained::from_raw` 接管；`handler` 在 `controller`
        // 注销前由 `DesignWebView` 持有，且只持有 `CallbackState` 的 `Arc`，不反向持有 `WKWebView`。
        unsafe {
            let config_raw: *mut AnyObject = msg_send![config_cls, alloc];
            let config = Retained::from_raw(msg_send![config_raw, init])?;

            let controller_raw: *mut AnyObject = msg_send![controller_cls, alloc];
            let controller = Retained::from_raw(msg_send![controller_raw, init])?;

            let () = msg_send![
                &*controller,
                addScriptMessageHandler: &*handler,
                name: &*handler_ns
            ];
            let () = msg_send![&*config, setUserContentController: &*controller];

            enable_developer_extras(&config);

            let zero = CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(0.0, 0.0));
            let webview_raw: *mut AnyObject = msg_send![webview_cls, alloc];
            let webview = Retained::from_raw(msg_send![
                webview_raw,
                initWithFrame: zero,
                configuration: &*config
            ])?;

            let () = msg_send![&*webview, setHidden: Bool::YES];
            let () = msg_send![content_view, addSubview: &*webview];

            Some(Self {
                webview: Some(webview),
                controller: Some(controller),
                handler: Some(handler),
                state,
                handler_name,
                visible: false,
                last_rect: None,
                last_url: None,
            })
        }
    }

    /// 按逻辑布局矩形 `rect`、窗口逻辑高度 `window_height_logical` 与缩放倍数 `zoom` 更新 `WKWebView` 的位置和尺寸。
    ///
    /// 若计算出的 `CGRect` 与上一次相同，则跳过 `setFrame:` 以避免多余布局。只能在主线程调用。
    pub fn set_frame(
        &mut self,
        window: &Window,
        rect: Rect,
        window_height_logical: f32,
        zoom: f32,
    ) {
        let Some(webview) = self.webview.as_deref() else {
            return;
        };
        let Some(content_view) = super::ns_view(window) else {
            return;
        };

        let zoom = f64::from(zoom);
        let x = f64::from(rect.x) * zoom;
        let w = (f64::from(rect.w) * zoom).max(0.0);
        let h = (f64::from(rect.h) * zoom).max(0.0);
        let y_top = f64::from(rect.y) * zoom;

        // SAFETY: `content_view` 与 `webview` 均来自主线程上仍然存活的窗口；`isFlipped`、
        // `bounds`、`setFrame:` 均为 `NSView` 公开方法。
        unsafe {
            let is_flipped: Bool = msg_send![content_view, isFlipped];
            let bounds: CGRect = msg_send![content_view, bounds];
            let view_height = if bounds.size.height > 0.0 {
                bounds.size.height
            } else {
                f64::from(window_height_logical) * zoom
            };
            let y = if is_flipped.as_bool() {
                y_top
            } else {
                view_height - (y_top + h)
            };
            let frame = CGRect::new(CGPoint::new(x, y), CGSize::new(w, h));
            if self.last_rect.is_some_and(|prev| rects_equal(prev, frame)) {
                return;
            }
            let () = msg_send![webview, setFrame: frame];
            self.last_rect = Some(frame);
        }
    }

    /// Makes the `WKWebView` fill the content view of `window` and follow its size (autoresizing
    /// width and height). Main thread only.
    pub fn fill(&mut self, window: &Window) {
        /// `NSViewWidthSizable | NSViewHeightSizable`.
        const FLEXIBLE: usize = 2 | 16;
        let Some(webview) = self.webview.as_deref() else {
            return;
        };
        let Some(content_view) = super::ns_view(window) else {
            return;
        };
        // SAFETY: `content_view` and `webview` belong to the live window on the main thread;
        // `bounds`, `setFrame:` and `setAutoresizingMask:` are public `NSView` methods.
        unsafe {
            let bounds: CGRect = msg_send![content_view, bounds];
            let () = msg_send![webview, setFrame: bounds];
            let () = msg_send![webview, setAutoresizingMask: FLEXIBLE];
            self.last_rect = Some(bounds);
        }
    }

    /// Shows the HTML page `html` (no base address: the page loads nothing else). A later
    /// [`Self::load_url`] loads even the address it loaded before. Main thread only.
    pub fn load_html(&mut self, html: &str) {
        let Some(webview) = self.webview.as_deref() else {
            return;
        };
        let Some(html) = ns_string(html) else {
            return;
        };
        self.last_url = None;
        // SAFETY: `webview` is a live `WKWebView`; `loadHTMLString:baseURL:` is public and takes a
        // nil base address. Main thread.
        unsafe {
            let _: *mut AnyObject = msg_send![
                webview,
                loadHTMLString: &*html,
                baseURL: std::ptr::null::<AnyObject>()
            ];
        }
    }

    /// Gives the keyboard to the `WKWebView`. Main thread only.
    pub fn focus(&self, window: &Window) {
        let (Some(webview), Some(ns_window)) = (self.webview.as_deref(), super::ns_window(window))
        else {
            return;
        };
        // SAFETY: both objects are live on the main thread; `makeFirstResponder:` is public.
        unsafe {
            let _: Bool = msg_send![ns_window, makeFirstResponder: webview];
        }
    }

    /// 若键盘焦点当前位于 `WKWebView` 或其子视图中，将 `NSWindow` 的第一响应者归还给内容视图，
    /// 让 Winc 的编辑器、输入法和弹窗恢复键盘输入。只能在主线程调用。
    pub fn blur(&self, window: &Window) {
        let Some(webview) = self.webview.as_deref() else {
            return;
        };
        if is_webview_focused(window, webview)
            && let (Some(ns_window), Some(content_view)) =
                (super::ns_window(window), super::ns_view(window))
        {
            // SAFETY: `ns_window` 与 `content_view` 均属于主线程上存活的 `winit` 窗口；
            // `makeFirstResponder:` 是 `NSWindow` 公开方法，返回 `BOOL`。
            unsafe {
                let _: Bool = msg_send![ns_window, makeFirstResponder: content_view];
            }
        }
    }

    /// 显示或隐藏 `WKWebView`。
    ///
    /// 隐藏时若键盘焦点仍位于 `WKWebView` 或其子视图中，会将 `NSWindow` 的第一响应者归还给内容视图，
    /// 让 Winc 的编辑器、输入法和弹窗立即恢复键盘输入。只能在主线程调用。
    pub fn set_visible(&mut self, window: &Window, visible: bool) {
        if self.visible == visible {
            return;
        }
        self.visible = visible;
        let Some(webview) = self.webview.as_deref() else {
            return;
        };

        // SAFETY: `webview` 为主线程上有效的 `WKWebView`；`setHidden:` 为 `NSView` 公开方法。
        unsafe {
            let () = msg_send![webview, setHidden: Bool::new(!visible)];
        }

        if !visible {
            self.blur(window);
        }
    }

    /// 当前 `WKWebView` 是否可见。
    #[allow(dead_code)]
    pub fn is_visible(&self) -> bool {
        self.visible
    }

    /// 加载 `url`；若与上次请求的 URL 完全相同则跳过重复加载。只能在主线程调用。
    pub fn load_url(&mut self, url: &str) {
        if self.last_url.as_deref() == Some(url) {
            return;
        }
        let Some(webview) = self.webview.as_deref() else {
            return;
        };
        let Some(url_str) = ns_string(url) else {
            return;
        };

        // SAFETY: `NSURL`、`NSURLRequest` 与 `WKWebView::loadRequest:` 均为公开 API，返回值先判空
        // 再使用；本函数在主线程调用。
        let loaded = unsafe {
            let ns_url: *mut AnyObject = msg_send![class!(NSURL), URLWithString: &*url_str];
            let Some(ns_url) = ns_url.as_ref() else {
                return;
            };
            let request: *mut AnyObject = msg_send![class!(NSURLRequest), requestWithURL: ns_url];
            let Some(request) = request.as_ref() else {
                return;
            };
            let _: *mut AnyObject = msg_send![webview, loadRequest: request];
            true
        };
        if loaded {
            self.last_url = Some(url.to_owned());
        }
    }

    /// 返回最近一次通过 [`Self::load_url`] 请求加载的 URL。
    #[allow(dead_code)]
    pub fn last_url(&self) -> Option<&str> {
        self.last_url.as_deref()
    }

    /// 清除缓存的 `last_url`，确保下一次 [`Self::load_url`] 即使 URL 相同也会重新加载。
    pub fn clear_last_url(&mut self) {
        self.last_url = None;
    }

    /// 将当前记录的 `last_url` 更新为 `url`（例如页面内部路由跳转后同步宿主状态）。
    pub fn set_last_url(&mut self, url: &str) {
        self.last_url = Some(url.to_owned());
    }

    /// 重新加载当前页面。只能在主线程调用。
    pub fn reload(&self) {
        let Some(webview) = self.webview.as_deref() else {
            return;
        };
        // SAFETY: `webview` 为主线程上有效的 `WKWebView`；`reload` 返回 `WKNavigation *`。
        unsafe {
            let _: *mut AnyObject = msg_send![webview, reload];
        }
    }

    /// 在当前页面上下文中执行一段 JavaScript（忽略返回值）。只能在主线程调用。
    pub fn eval_js(&self, js: &str) {
        let Some(webview) = self.webview.as_deref() else {
            return;
        };
        let Some(script) = ns_string(js) else {
            return;
        };
        // SAFETY: `webview` 与 `script` 均有效，`completionHandler` 传空指针表示不接收异步回调；
        // 本函数在主线程调用。
        unsafe {
            let () = msg_send![
                webview,
                evaluateJavaScript: &*script,
                completionHandler: std::ptr::null::<AnyObject>()
            ];
        }
    }

    /// 判断 `window` 当前的第一响应者是否为本 `WKWebView` 或其子视图。只能在主线程调用。
    #[allow(dead_code)]
    pub fn has_focus(&self, window: &Window) -> bool {
        self.webview
            .as_deref()
            .is_some_and(|webview| is_webview_focused(window, webview))
    }
}

impl Drop for DesignWebView {
    fn drop(&mut self) {
        self.state.closed.store(true, Ordering::Release);
        if let Ok(mut guard) = self.state.callback.try_lock() {
            *guard = None;
        }

        let Some(webview) = self.webview.take() else {
            return;
        };
        let controller = self.controller.take();
        let handler = self.handler.take();
        let name = self.handler_name;

        // SAFETY: `pthread_main_np` 是线程安全的系统调用，在主线程上返回非 0。
        let on_main = unsafe { libc::pthread_main_np() != 0 };
        if on_main {
            teardown_on_main(webview, controller, handler, name);
        } else {
            let payload = Box::into_raw(Box::new(TeardownPayload {
                webview,
                controller,
                handler,
                name,
            }));
            // SAFETY: `_dispatch_main_q` 是 `libSystem` 导出的主队列符号；`payload` 的所有权唯一
            // 移交给主队列上的 `teardown_trampoline`，在那里完成清理与释放。
            unsafe {
                dispatch_async_f(
                    std::ptr::addr_of!(_dispatch_main_q),
                    payload.cast(),
                    teardown_trampoline,
                );
            }
        }
    }
}

/// 转移到主线程清理的 Objective-C 对象集合。
struct TeardownPayload {
    webview: Retained<AnyObject>,
    controller: Option<Retained<AnyObject>>,
    handler: Option<Retained<MeruScriptMessageHandler>>,
    name: &'static str,
}

// SAFETY: `TeardownPayload` 仅通过 `dispatch_async_f` 移交给主队列并在主线程解包与释放。
unsafe impl Send for TeardownPayload {}

/// 主队列清理入口：恢复 `TeardownPayload` 并执行 [`teardown_on_main`]。
extern "C" fn teardown_trampoline(ctx: *mut c_void) {
    if ctx.is_null() {
        return;
    }
    // SAFETY: `ctx` 由 `DesignWebView::drop` 通过 `Box::into_raw` 创建，并由 `dispatch_async_f`
    // 在主线程上精确调用一次。
    let payload = unsafe { Box::from_raw(ctx.cast::<TeardownPayload>()) };
    teardown_on_main(
        payload.webview,
        payload.controller,
        payload.handler,
        payload.name,
    );
}

/// 在主线程上注销消息处理器、停止加载并将 `WKWebView` 从视图树移除。
fn teardown_on_main(
    webview: Retained<AnyObject>,
    controller: Option<Retained<AnyObject>>,
    handler: Option<Retained<MeruScriptMessageHandler>>,
    name: &str,
) {
    if let (Some(controller), Some(name)) = (controller, ns_string(name)) {
        // SAFETY: 在主线程调用；`controller` 为有效的 `WKUserContentController`，`name` 为有效的
        // `NSString`。
        unsafe {
            let () = msg_send![&*controller, removeScriptMessageHandlerForName: &*name];
        }
    }
    // SAFETY: 在主线程调用；`webview` 为有效的 `WKWebView`，`stopLoading` 与
    // `removeFromSuperview` 均为公开方法。
    unsafe {
        let () = msg_send![&*webview, stopLoading];
        let () = msg_send![&*webview, removeFromSuperview];
    }
    drop(handler);
    drop(webview);
}

/// 处理来自 `WebKit` 的脚本消息；若消息体不是 `NSString` 或宿主已销毁则忽略。
fn handle_script_message(state: &CallbackState, message: &AnyObject) {
    if state.closed.load(Ordering::Acquire) {
        return;
    }
    // SAFETY: `message` 是 WebKit 在主线程传入的有效 `WKScriptMessage`；读取 `body` 后先检查
    // `isKindOfClass: [NSString class]` 再交给 `rust_string`。
    let text = unsafe {
        let body: *mut AnyObject = msg_send![message, body];
        let Some(body) = body.as_ref() else {
            return;
        };
        let is_string: Bool = msg_send![body, isKindOfClass: class!(NSString)];
        if !is_string.as_bool() {
            return;
        }
        rust_string(body)
    };
    let Some(text) = text else {
        return;
    };
    // SAFETY: as above, `message` is a live `WKScriptMessage` on the main thread.
    let frame = unsafe { script_frame(message) };

    let cb = state
        .callback
        .lock()
        .ok()
        .and_then(|mut guard| guard.take());
    let Some(cb) = cb else {
        return;
    };
    cb(text, frame);

    if !state.closed.load(Ordering::Acquire)
        && let Ok(mut guard) = state.callback.lock()
        && !state.closed.load(Ordering::Acquire)
        && guard.is_none()
    {
        *guard = Some(cb);
    }
}

/// The frame that posted `message`: `frameInfo.isMainFrame` and `frameInfo.securityOrigin`.
///
/// # Safety
///
/// `message` must be a live `WKScriptMessage`, used on the main thread.
unsafe fn script_frame(message: &AnyObject) -> ScriptFrame {
    let unknown = ScriptFrame {
        main_frame: false,
        origin: String::new(),
    };
    // SAFETY: by the caller, `message` is a live `WKScriptMessage`. `frameInfo` (`WKFrameInfo`),
    // `isMainFrame`, `securityOrigin` (`WKSecurityOrigin`, macOS 10.11), `protocol`, `host` and
    // `port` (`NSInteger`) are public; every object is checked for nil before it is used.
    unsafe {
        let info: *mut AnyObject = msg_send![message, frameInfo];
        let Some(info) = info.as_ref() else {
            return unknown;
        };
        let main: Bool = msg_send![info, isMainFrame];
        let origin: *mut AnyObject = msg_send![info, securityOrigin];
        let Some(origin) = origin.as_ref() else {
            return ScriptFrame {
                main_frame: main.as_bool(),
                ..unknown
            };
        };
        let text = |object: *mut AnyObject| object.as_ref().and_then(|s| rust_string(s));
        let protocol = text(msg_send![origin, protocol]).unwrap_or_default();
        let host = text(msg_send![origin, host]).unwrap_or_default();
        let port: isize = msg_send![origin, port];
        ScriptFrame {
            main_frame: main.as_bool(),
            origin: origin_text(&protocol, &host, port),
        }
    }
}

/// `protocol://host:port` of a security origin; no `:port` for port 0 (the protocol's own), and
/// empty for an opaque origin (no protocol).
fn origin_text(protocol: &str, host: &str, port: isize) -> String {
    match (protocol.is_empty(), port) {
        (true, _) => String::new(),
        (false, 0) => format!("{protocol}://{host}"),
        (false, port) => format!("{protocol}://{host}:{port}"),
    }
}

/// 判断 `window` 的第一响应者是否为 `webview` 或其子视图。
fn is_webview_focused(window: &Window, webview: &AnyObject) -> bool {
    let Some(ns_window) = super::ns_window(window) else {
        return false;
    };
    // SAFETY: `ns_window` 与 `webview` 均为主线程上有效的 `AppKit`/`WebKit` 对象；调用
    // `isDescendantOf:` 前先通过 `isKindOfClass:` 确认第一响应者是 `NSView`。
    unsafe {
        let responder: *mut AnyObject = msg_send![ns_window, firstResponder];
        let Some(responder) = responder.as_ref() else {
            return false;
        };
        if std::ptr::eq(responder, webview) {
            return true;
        }
        let is_view: Bool = msg_send![responder, isKindOfClass: class!(NSView)];
        if !is_view.as_bool() {
            return false;
        }
        let is_descendant: Bool = msg_send![responder, isDescendantOf: webview];
        is_descendant.as_bool()
    }
}

/// 若 `WKWebViewConfiguration.preferences` 支持 `developerExtrasEnabled`，安全启用 Web Inspector。
///
/// # Safety
///
/// `config` 必须是主线程上有效的 `WKWebViewConfiguration`。
unsafe fn enable_developer_extras(config: &AnyObject) {
    // SAFETY: 由调用方保证 `config` 有效；先检查 `preferences` 非空与 `respondsToSelector:` 再通过
    // KVC 设置布尔值，避免不存在该键时触发异常。
    unsafe {
        let prefs: *mut AnyObject = msg_send![config, preferences];
        let Some(prefs) = prefs.as_ref() else {
            return;
        };
        let responds: Bool = msg_send![prefs, respondsToSelector: sel!(developerExtrasEnabled)];
        if !responds.as_bool() {
            return;
        }
        let Some(key) = ns_string("developerExtrasEnabled") else {
            return;
        };
        let yes_num: *mut AnyObject = msg_send![class!(NSNumber), numberWithBool: Bool::YES];
        if let Some(yes_num) = yes_num.as_ref() {
            let () = msg_send![prefs, setValue: yes_num, forKey: &*key];
        }
    }
}

/// 确保 `WebKit.framework` 已加载到当前进程（未自动加载时兜底加载系统框架）。
fn ensure_webkit_loaded() {
    if AnyClass::get(c"WKWebView").is_some() {
        return;
    }
    let Some(path) = ns_string("/System/Library/Frameworks/WebKit.framework") else {
        return;
    };
    // SAFETY: `NSBundle` 是 Foundation 公开类，`bundleWithPath:` 与 `load` 均为公开方法。
    unsafe {
        let bundle: *mut AnyObject = msg_send![class!(NSBundle), bundleWithPath: &*path];
        if let Some(bundle) = bundle.as_ref() {
            let _: Bool = msg_send![bundle, load];
        }
    }
}

/// Marks `window` as the canvas window (see [`is_canvas_window`]) and paints its background, and
/// so its transparent title bar, in Meru's frame color `rgb` (0 to 1 each). Main thread only.
pub fn style_canvas_window(window: &Window, (r, g, b): (f64, f64, f64)) {
    let (Some(ns_window), Some(id)) = (super::ns_window(window), ns_string(CANVAS_WINDOW_ID))
    else {
        return;
    };
    // SAFETY: `ns_window` is the live `NSWindow` of `window` on the main thread. `setIdentifier:`
    // (`NSUserInterfaceItemIdentification`), `NSColor colorWithSRGBRed:green:blue:alpha:` and
    // `setBackgroundColor:` are public; the color is autoreleased and retained by the window.
    unsafe {
        let () = msg_send![ns_window, setIdentifier: &*id];
        let color: *mut AnyObject = msg_send![
            class!(NSColor),
            colorWithSRGBRed: r,
            green: g,
            blue: b,
            alpha: 1.0f64
        ];
        if let Some(color) = color.as_ref() {
            let () = msg_send![ns_window, setBackgroundColor: color];
        }
    }
}

/// Whether the `NSWindow` `window` is the canvas window (see [`style_canvas_window`]).
///
/// # Safety
///
/// `window` must be a live `NSWindow`, used on the main thread.
pub(super) unsafe fn is_canvas_window(window: &AnyObject) -> bool {
    // SAFETY: by the caller, `window` is a live `NSWindow`; `identifier` is a public property
    // that may be nil.
    unsafe {
        let id: *mut AnyObject = msg_send![window, identifier];
        id.as_ref()
            .and_then(|id| rust_string(id))
            .is_some_and(|id| id == CANVAS_WINDOW_ID)
    }
}

/// 按精确位模式比较两个 `CGRect` 是否相同。
fn rects_equal(a: CGRect, b: CGRect) -> bool {
    a.origin.x.to_bits() == b.origin.x.to_bits()
        && a.origin.y.to_bits() == b.origin.y.to_bits()
        && a.size.width.to_bits() == b.size.width.to_bits()
        && a.size.height.to_bits() == b.size.height.to_bits()
}

#[link(name = "WebKit", kind = "framework")]
unsafe extern "C" {}

// SAFETY: `_dispatch_main_q` 与 `dispatch_async_f` 是 `libSystem`（`libdispatch`）导出的标准 ABI
// 符号，签名与 `<dispatch/queue.h>` 一致。
unsafe extern "C" {
    static _dispatch_main_q: c_void;
    fn dispatch_async_f(
        queue: *const c_void,
        context: *mut c_void,
        work: extern "C" fn(*mut c_void),
    );
}

#[cfg(test)]
mod tests {
    use super::origin_text;

    #[test]
    fn origins_read_as_the_page_writes_them() {
        assert_eq!(
            origin_text("http", "127.0.0.1", 52011),
            "http://127.0.0.1:52011"
        );
        assert_eq!(
            origin_text("https", "example.com", 0),
            "https://example.com"
        );
        // An opaque origin (a `srcdoc` frame, a sandboxed frame, a page without a base address).
        assert_eq!(origin_text("", "", 0), "");
    }
}
