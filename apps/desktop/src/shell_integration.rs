//! Windows 资源管理器集成：把 Oxide 注册到右键「打开方式」。
//!
//! 全部写在 `HKCU\Software\Classes` 下，不需要管理员权限，也不会污染系统级关联：
//! - `Applications\light-editor.exe`：让「打开方式」对话框里能选到本程序；
//! - `*\shell\Oxide`：所有文件右键 → 用 Oxide 打开；
//! - `Directory\shell\Oxide`：文件夹右键 → 作为工作区打开。
//!
//! 卸载时把这三棵子树整棵删掉即可（`RegDeleteTreeW`）。

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::PathBuf;

use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_OPTION_NON_VOLATILE, REG_SZ, RegCloseKey,
    RegCreateKeyExW, RegDeleteTreeW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
};
use windows::Win32::UI::Shell::{SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify};
use windows::core::PCWSTR;

const APP_KEY: &str = r"Software\Classes\Applications\oxide.exe";
const FILE_KEY: &str = r"Software\Classes\*\shell\Oxide";
const DIR_KEY: &str = r"Software\Classes\Directory\shell\Oxide";

/// 改名前的键：卸载时一起清掉，避免老用户的右键菜单里留着"Light Editor"。
const LEGACY_KEYS: &[&str] = &[
    r"Software\Classes\Applications\light-editor.exe",
    r"Software\Classes\*\shell\LightEditor",
    r"Software\Classes\Directory\shell\LightEditor",
];

fn wide(s: &str) -> Vec<u16> {
    OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

fn exe_path() -> Result<PathBuf, String> {
    std::env::current_exe().map_err(|e| format!("无法获取程序路径: {e}"))
}

/// 写一个字符串值（`name = None` 表示默认值）。
fn set_string(subkey: &str, name: Option<&str>, value: &str) -> Result<(), String> {
    let sub = wide(subkey);
    let mut key = HKEY::default();
    let status = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(sub.as_ptr()),
            None,
            PCWSTR(std::ptr::null()),
            REG_OPTION_NON_VOLATILE,
            KEY_READ | KEY_WRITE,
            None,
            &mut key,
            None,
        )
    };
    if status != ERROR_SUCCESS {
        return Err(format!("创建注册表键失败 {subkey}: {}", status.0));
    }

    let name_wide = name.map(wide);
    let data: Vec<u16> = OsStr::new(value)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let bytes: &[u8] = unsafe {
        std::slice::from_raw_parts(
            data.as_ptr() as *const u8,
            data.len() * std::mem::size_of::<u16>(),
        )
    };
    let name_ptr = name_wide
        .as_ref()
        .map(|w| PCWSTR(w.as_ptr()))
        .unwrap_or(PCWSTR(std::ptr::null()));

    let status = unsafe { RegSetValueExW(key, name_ptr, None, REG_SZ, Some(bytes)) };
    let _ = unsafe { RegCloseKey(key) };
    if status != ERROR_SUCCESS {
        return Err(format!("写入注册表值失败 {subkey}: {}", status.0));
    }
    Ok(())
}

fn delete_tree(subkey: &str) -> Result<(), String> {
    let sub = wide(subkey);
    let status = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(sub.as_ptr())) };
    let _ = status.0;
    // 键不存在也算成功（ERROR_FILE_NOT_FOUND = 2）
    if status != ERROR_SUCCESS && status.0 != 2 {
        return Err(format!("删除注册表键失败 {subkey}: {}", status.0));
    }
    Ok(())
}

fn notify_shell() {
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
}

/// 生成给右键菜单用的命令行：`"exe" "%1"`。
fn open_command(exe: &PathBuf, arg_prefix: &str) -> String {
    let exe = exe.display().to_string();
    if arg_prefix.is_empty() {
        format!("\"{exe}\" \"%1\"")
    } else {
        format!("\"{exe}\" {arg_prefix} \"%1\"")
    }
}

/// 是否已经注册（以文件右键菜单那一项为准）。
///
/// 用 `RegOpenKeyExW` 而不是 `RegCreateKeyExW`：后者查一次就会顺手把键建出来，
/// 会让"没注册"永远变成"注册了"。
pub fn is_registered() -> bool {
    let sub = wide(FILE_KEY);
    let mut key = HKEY::default();
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(sub.as_ptr()),
            None,
            KEY_READ,
            &mut key,
        )
    };
    if status == ERROR_SUCCESS {
        let _ = unsafe { RegCloseKey(key) };
        true
    } else {
        false
    }
}

/// 右键菜单当前指向的命令行（`None` 表示没注册）。
///
/// 设置页用它判断"注册过了，但指向的是移动前的旧 exe"。
pub fn registered_command() -> Option<String> {
    let sub = wide(&format!(r"{FILE_KEY}\command"));
    let mut key = HKEY::default();
    if unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(sub.as_ptr()),
            None,
            KEY_READ,
            &mut key,
        )
    } != ERROR_SUCCESS
    {
        return None;
    }
    let mut buf = vec![0u16; 2048];
    let mut size = (buf.len() * std::mem::size_of::<u16>()) as u32;
    let status = unsafe {
        RegQueryValueExW(
            key,
            PCWSTR(std::ptr::null()),
            None,
            None,
            Some(buf.as_mut_ptr() as *mut u8),
            Some(&mut size),
        )
    };
    let _ = unsafe { RegCloseKey(key) };
    if status != ERROR_SUCCESS {
        return None;
    }
    let len = (size as usize / std::mem::size_of::<u16>()).saturating_sub(1);
    Some(String::from_utf16_lossy(&buf[..len.min(buf.len())]))
}

/// 右键菜单是否指向当前这个 exe（换目录/改名后会是 false）。
pub fn points_to_current_exe() -> bool {
    let Some(command) = registered_command() else {
        return false;
    };
    match exe_path() {
        Ok(exe) => command
            .to_lowercase()
            .contains(&exe.display().to_string().to_lowercase()),
        Err(_) => false,
    }
}

/// 注册右键「用 Oxide 打开」与「打开为工作区」。
pub fn register() -> Result<(), String> {
    let exe = exe_path()?;
    let exe_text = exe.display().to_string();

    // 1) 「打开方式」列表里出现本程序
    set_string(APP_KEY, Some("FriendlyAppName"), "Oxide")?;
    set_string(
        &format!(r"{APP_KEY}\DefaultIcon"),
        None,
        &format!("\"{exe_text}\",0"),
    )?;
    set_string(
        &format!(r"{APP_KEY}\shell\open\command"),
        None,
        &open_command(&exe, ""),
    )?;

    // 2) 所有文件的右键菜单
    set_string(FILE_KEY, None, "用 Oxide 打开")?;
    set_string(FILE_KEY, Some("Icon"), &format!("\"{exe_text}\",0"))?;
    set_string(
        &format!(r"{FILE_KEY}\command"),
        None,
        &open_command(&exe, ""),
    )?;

    // 3) 文件夹右键：作为工作区打开
    set_string(DIR_KEY, None, "在 Oxide 中打开工作区")?;
    set_string(DIR_KEY, Some("Icon"), &format!("\"{exe_text}\",0"))?;
    set_string(
        &format!(r"{DIR_KEY}\command"),
        None,
        &open_command(&exe, "--folder"),
    )?;

    notify_shell();
    Ok(())
}

/// 移除上面写入的所有键。
pub fn unregister() -> Result<(), String> {
    delete_tree(FILE_KEY)?;
    delete_tree(DIR_KEY)?;
    delete_tree(APP_KEY)?;
    // 改名前的键：存在就删，不存在不算错
    for key in LEGACY_KEYS {
        let _ = delete_tree(key);
    }
    notify_shell();
    Ok(())
}
