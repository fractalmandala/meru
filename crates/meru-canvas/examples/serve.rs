//! Starts the canvas server as Meru does and prints, as one line of JSON, what Meru's canvas
//! window would load: the address, the secret, the project canvas and the sign-in address.
//! The server stops when standard input closes (or Enter is pressed).
//!
//! `cargo run -p meru-canvas --example serve -- <data folder> [project name] [canvas id]`
//!
//! A tool for headless checks of the canvas page (a browser in place of the `WKWebView`).

use std::io::BufRead;
use std::path::PathBuf;

fn main() {
    let mut args = std::env::args().skip(1);
    let Some(data_dir) = args.next().map(PathBuf::from) else {
        eprintln!("usage: serve <data folder> [project name] [canvas id]");
        std::process::exit(2);
    };
    let name = args.next().unwrap_or_else(|| "canvas".to_owned());
    let remembered = args.next();
    let started = meru_canvas::Options::for_meru(None, data_dir).and_then(|options| {
        meru_canvas::DoopServer::start(&options, |log| {
            eprintln!("the canvas server exited:\n{}", log.join("\n"));
        })
    });
    let server = match started {
        Ok(server) => server,
        Err(error) => {
            eprintln!("{}\n{}", error.message, error.log.join("\n"));
            std::process::exit(1);
        }
    };
    let client = server.client();
    let canvas = match client.ensure_canvas(remembered.as_deref(), &name) {
        Ok(canvas) => canvas,
        Err(error) => {
            eprintln!("{error}");
            std::process::exit(1);
        }
    };
    let line = serde_json::json!({
        "base": client.base_url(),
        "secret": server.secret(),
        "pid": server.pid(),
        "canvasId": canvas.id,
        "signIn": client.sign_in_url(&format!("/c/{}", canvas.id)),
    });
    println!("{line}");
    let _ = std::io::stdin().lock().lines().next();
    drop(server);
}
