#[tauri::command]
fn greeting(name: &str) -> String {
    format!("Welcome to the board, {name}")
}

fn main() {
    println!("Board is ready");
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![greeting])
        .run(tauri::generate_context!())
        .expect("the board runs");
}
