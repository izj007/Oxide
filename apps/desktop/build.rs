//! 把设计好的应用图标编译进 exe 资源。
//!
//! dx 会写自己的 resource.lib（内置图标，英文语系），所以这里的 app.rc 用中文语系
//! 声明同名资源，既避开"资源重复"的链接错误，又让中文系统优先使用我们的图标。
//! `embed-resource` 通过 vswhere 找 Windows SDK 的 rc.exe；找不到时静默跳过。

fn main() {
    println!("cargo:rerun-if-changed=app.rc");
    println!("cargo:rerun-if-changed=assets/app-icon.ico");

    #[cfg(windows)]
    {
        let _ = embed_resource::compile("app.rc", embed_resource::NONE);
    }
}
