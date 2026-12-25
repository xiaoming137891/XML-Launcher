fn main() {
    // 图标变更后强制重新嵌入 Windows 资源，确保任务栏使用新图标
    println!("cargo:rerun-if-changed=icons/icon.ico");
    println!("cargo:rerun-if-changed=icons/icon.png");
    tauri_build::build()
}
