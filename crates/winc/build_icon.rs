//! Converts an ICO file into a Windows resource file (`.res`); the linker accepts this format directly, eliminating the need for a resource compiler.

/// Resource type: individual icon.
const RT_ICON: u16 = 3;
/// Resource type: icon group, listing various sizes of the same icon.
const RT_GROUP_ICON: u16 = 14;
/// Resource memory flags: movable, load-on-demand, and discardable.
const MEMORY_FLAGS: u16 = 0x1030;
/// Resource language: language-neutral.
const NEUTRAL_LANGUAGE: u16 = 0;
/// Length of an ICO file header.
const ICO_HEADER: usize = 6;
/// Length of an ICO directory entry.
const ICO_ENTRY: usize = 16;

/// Converts the contents of an ICO file (`ico`) into a `.res` file; `group` serves as the identifier for the icon group.
///
/// Individual sizes are numbered starting from 1. Returns `None` if the file header is invalid or if any directory entry extends beyond the file's bounds.
/// 
pub fn icon_resources(ico: &[u8], group: u16) -> Option<Vec<u8>> {
    let word = |at: usize| Some(u16::from_le_bytes(ico.get(at..at + 2)?.try_into().ok()?));
    let long = |at: usize| Some(u32::from_le_bytes(ico.get(at..at + 4)?.try_into().ok()?));
    if word(0)? != 0 || word(2)? != 1 {
        return None;
    }
    let count = word(4)?;

		// A `.res` file begins with an empty record—where both the type and name are 0—to distinguish it from the 16-bit format.
    let mut res = Vec::new();
    push_resource(&mut res, 0, 0, 0, 0, &[]);

    let mut directory = vec![0, 0, 1, 0];
    directory.extend(count.to_le_bytes());
    for id in 1..=count {
        let entry = ICO_HEADER + ICO_ENTRY * usize::from(id - 1);
        let size = long(entry + 8)?;
        let offset = long(entry + 12)? as usize;
        let image = ico.get(offset..offset.checked_add(size as usize)?)?;
        push_resource(&mut res, RT_ICON, id, MEMORY_FLAGS, NEUTRAL_LANGUAGE, image);
        // 前 12 字节（尺寸、颜色数、位面、位深、数据长度）两种目录相同，最后的文件偏移换成编号。
        directory.extend(ico.get(entry..entry + 12)?);
        directory.extend(id.to_le_bytes());
    }
    push_resource(
        &mut res,
        RT_GROUP_ICON,
        group,
        MEMORY_FLAGS,
        NEUTRAL_LANGUAGE,
        &directory,
    );
    Some(res)
}

/// Appends a resource entry to `res`; both the type and name are numeric IDs, and the entry is aligned to 4 bytes.
fn push_resource(res: &mut Vec<u8>, kind: u16, name: u16, flags: u16, language: u16, data: &[u8]) {
    res.extend((data.len() as u32).to_le_bytes());
    res.extend(32u32.to_le_bytes());
    res.extend([0xff, 0xff]);
    res.extend(kind.to_le_bytes());
    res.extend([0xff, 0xff]);
    res.extend(name.to_le_bytes());
    //Data version.
    res.extend(0u32.to_le_bytes());
    res.extend(flags.to_le_bytes());
    res.extend(language.to_le_bytes());
    // Versions and features.
    res.extend([0; 8]);
    res.extend(data);
    res.resize(res.len().next_multiple_of(4), 0);
}
