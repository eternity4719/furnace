// 发布版不弹控制台窗口
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;
mod history;
mod webview2;

fn main() {
    // 缺 WebView2 时 Tauri 自己弹一个英文报错框就退出,轮不到下面的中文提示,所以在它之前先查
    if !webview2::available() {
        webview2::prompt_install();
        return;
    }
    let result = tauri::Builder::default()
        .manage(commands::BenchState::default())
        .invoke_handler(tauri::generate_handler![
            commands::get_hardware_info,
            commands::hardware_text,
            commands::get_serials,
            commands::list_disks_for_bench,
            commands::list_gpus_for_bench,
            commands::precheck,
            commands::start_benchmark,
            commands::cancel_benchmark,
            commands::bench_status,
            commands::list_history,
            commands::delete_history,
            commands::export_json,
            commands::export_png,
            commands::reveal_path,
            commands::app_info,
            commands::open_repository,
            commands::open_driver_page,
            commands::open_data_dir,
        ])
        .run(tauri::generate_context!());
    // 没有控制台,出错不能无声闪退:弹窗说明
    if let Err(e) = result {
        webview2::report_startup_error(&e.to_string());
    }
}
