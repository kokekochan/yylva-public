const USAGE: &str = "Usage: yylva-d [--help | --version]";

fn main() {
    // Information and usage errors must not initialize a profile, acquire
    // a daemon lock or start a service. Keep the no-argument service path.
    let mut args = std::env::args_os().skip(1);
    if let Some(flag) = args.next() {
        match (flag.to_str(), args.next()) {
            (Some("--help" | "-h"), None) => {
                println!(
                    "{USAGE}\n\nRun the Yylva loopback daemon in the foreground. Stop with Ctrl+C or SIGTERM.\nYYLVA_BACKEND selects opencode, codex, native or none."
                );
            }
            (Some("--version" | "-V"), None) => {
                println!(
                    "yylva-d {} (protocol {})",
                    env!("CARGO_PKG_VERSION"),
                    yylva_core::PROTOCOL_VERSION
                );
            }
            _ => {
                eprintln!("{USAGE}");
                std::process::exit(2);
            }
        }
        return;
    }
    if let Err(error) = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|error| error.to_string())
        .and_then(|runtime| runtime.block_on(yylva_daemon::run()))
    {
        eprintln!("yylva-d: {error}");
        std::process::exit(1);
    }
}
