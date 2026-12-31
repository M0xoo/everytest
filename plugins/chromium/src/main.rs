#[tokio::main]
async fn main() -> std::io::Result<()> {
    everytest_plugin_sdk::serve(everytest_chromium::Chromium::default()).await
}
