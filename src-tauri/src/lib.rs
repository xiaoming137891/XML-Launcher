//! Minecraft Java 版启动器后端
pub mod commands;
pub mod error;
pub mod models;
pub mod util;

use commands::{
    account, download, gpu, java, launch, library, log, mcmod, modpack, p2p, profile, schematic, schematic_textures,
    settings, skin, skin_defaults, ui, update, version,
};

/// 启动器主体
pub fn run() {
    if std::env::var_os("WEBVIEW2_USER_DATA_FOLDER").is_none() && util::exe_dir().join("isolated-test.txt").is_file() {
        std::env::set_var("WEBVIEW2_USER_DATA_FOLDER",util::launcher_dir().join("WebView2"));
    }
    update::identify_build();
    // panic 不 panic 崩窗口：捕获并记录
    std::panic::set_hook(Box::new(|info| {
        util::append_log("ERROR", &format!("后端 panic: {}", info));
    }));

    // 必须在 WebView2 创建前注入 GPU 渲染偏好
    gpu::apply_webview2_gpu_env();

    let handler: fn(tauri::ipc::Invoke<tauri::Wry>) -> bool = tauri::generate_handler![
        commands::server::server_action,
        // 版本与下载
        version::fetch_remote_versions,
        version::get_local_versions,
        version::get_version_detail,
        version::install_version,
        version::repair_version,
        version::delete_version,
        version::rename_version,
        version::set_version_icon,
        version::fetch_loader_versions,
        version::install_loader,
        version::install_fabric_api,
        library::optifabric::install_optifabric,
        // Modrinth
        download::resource_categories,
        download::search_modrinth,
        download::get_project,
        download::get_project_versions,
        download::install_mod,
        download::resolve_dependencies,
        // CurseForge（MCIM 镜像）
        download::search_curseforge,
        download::get_curseforge_versions,
        download::get_curseforge_file_page,
        download::get_mod_save_directory,
        download::save_mod_file,
        download::resolve_curseforge_dependencies,
        download::install_curseforge,
        download::install_curseforge_modpack,
        download::list_mods,
        download::list_folder_files,
        download::check_mod_updates,
        commands::transfers::control_download,
        library::classify_archive,
        library::list_worlds,
        library::import_data_pack,
        library::download_data_pack,
        library::move_mods_to_backup,
        library::restore_mods,
        library::import_resource,
        library::copy_version,
        library::update_mod,
        library::undo_mod_update,
        download::toggle_mod,
        download::delete_mod,
        download::delete_folder_file,
        download::import_jar,
        // MC百科模组中文介绍
        mcmod::mcmod_lookup,
        // 自定义 UI / 皮肤配置
        ui::load_ui_theme,
        ui::save_ui_theme,
        ui::reset_ui_theme,
        ui::load_home,
        ui::save_home,
        // P2P 联机 / 文件传输
        p2p::get_p2p_info,
        p2p::list_virtual_adapters,
        p2p::set_p2p_adapter,
        p2p::p2p_status,
        p2p::p2p_start,
        p2p::p2p_stop,
        p2p::room::create_game_room,
        p2p::room::join_game_room,
        p2p::room::leave_game_room,
        p2p::room::get_game_room,
        p2p::p2p_share_file,
        p2p::p2p_receive_file,
        p2p::p2p_open_downloads,
        // GitHub Releases
        update::update_config,
        update::save_update_config,
        update::check_update,
        update::download_update,
        update::install_update,
        update::update_build_version,
        update::publish_update,
        // 整合包
        modpack::inspect_modpack,
        modpack::migrate_loader,
        modpack::install_modpack,
        modpack::install_local_modpack,
        modpack::download_modpack,
        modpack::export_modpack,
        // 启动
        launch::launch_game,
        launch::cancel_launch,
        launch::get_launch_progress,
        launch::stop_game,
        launch::get_game_state,
        // 账号
        account::get_accounts,
        account::add_offline_account,
        account::remove_account,
        account::select_account,
        account::ms_start_login,
        account::ms_poll_login,
        // Java
        java::scan_java,
        java::recommend_java,
        java::ensure_java,
        java::pick_java_path,
        // 设置与目录
        commands::shortcut::requested_instance,
        commands::shortcut::export_launch_script,
        profile::save_instance_profile,
        settings::get_settings,
        settings::save_settings,
        launch::preview_launch_memory,
        settings::portable::export_launch_preferences,
        settings::portable::import_launch_preferences,
        settings::get_download_engine_info,
        settings::get_game_dir,
        // 皮肤
        skin::list_skins,
        skin::read_skin,
        skin::import_skin,
        skin::save_skin_data,
        skin::delete_skin,
        skin::rename_skin,
        skin::list_capes,
        skin::read_cape,
        skin::import_cape,
        skin::delete_cape,
        skin::get_account_skin,
        skin::refresh_skin_cache,
        skin::apply_skin,
        skin::apply_skin_data,
        skin_defaults::list_default_skins,
        // 投影 / 原理图
        schematic::scan_schematics,
        schematic::read_schematic_preview,
        schematic::rename_schematic,
        schematic::delete_schematic,
        schematic::open_schematic,
        schematic_textures::read_block_textures,
        // GPU 渲染
        gpu::get_gpu_status,
        gpu::apply_gpu_rendering,
        settings::get_launcher_dir,
        settings::open_path,
        settings::open_version_dir,
        settings::open_mods_dir,
        settings::open_version_folder,
        settings::import_schematic,
        settings::scan_lan_worlds,
        settings::ensure_version_dirs,
        // 日志
        log::read_logs,
        log::list_log_files,
        log::clear_logs,
        log::get_crash_reports,
        log::read_crash_report,
    ];

    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_fs::init())
        .plugin(tauri_plugin_shell::init())
        .plugin(tauri_plugin_dialog::init())
        .on_window_event(|window,event| {
            if let tauri::WindowEvent::CloseRequested {api,..} = event {
                if window.label()=="main" && commands::server::busy() {
                    use tauri::Emitter;
                    api.prevent_close();
                    let _=window.emit("server-close-request",());
                }
            }
        })
        .invoke_handler(handler)
        .run(tauri::generate_context!())
        .expect("启动器初始化失败");
}
