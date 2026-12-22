use std::io::{self, BufReader};
use std::net::{SocketAddr, TcpStream};
use std::path::PathBuf;
use std::time::Duration;

use kinetixdm_lib::browser_bridge::protocol::{
    bridge_config_path, default_app_data_dir, read_length_prefixed_json,
    write_length_prefixed_json, BridgeEndpoint, BridgeEnvelope, BrowserMessage, BrowserResponse,
    MAX_NATIVE_MESSAGE_BYTES,
};
use kinetixdm_lib::browser_bridge::registry::{
    query_browser_host_status, register_native_host, unregister_native_host,
};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(3);
const IO_TIMEOUT: Duration = Duration::from_secs(20);

fn run_cli(args: &[String]) -> Option<Result<(), String>> {
    let flag = args.first()?.as_str();
    match flag {
        "--register" => {
            let ext_id = args
                .windows(2)
                .find(|w| w[0] == "--extension-id")
                .map(|w| w[1].clone())
                .ok_or_else(|| "Missing --extension-id <32-char-id>".to_string());
            Some(ext_id.and_then(|id| {
                let app_data = default_app_data_dir()?;
                let exe_path = std::env::current_exe()
                    .map_err(|e| format!("Cannot locate host executable: {e}"))?;
                let status = register_native_host(&app_data, &exe_path, &id)?;
                println!("{}", serde_json::to_string_pretty(&status).unwrap_or_default());
                Ok(())
            }))
        }
        "--unregister" => Some((|| {
            let app_data = default_app_data_dir()?;
            let status = unregister_native_host(&app_data)?;
            println!("{}", serde_json::to_string_pretty(&status).unwrap_or_default());
            Ok(())
        })()),
        "--status" => Some((|| {
            let app_data = default_app_data_dir()?;
            let exe_path = std::env::current_exe().ok();
            let status = query_browser_host_status(&app_data, exe_path.as_deref());
            println!("{}", serde_json::to_string_pretty(&status).unwrap_or_default());
            Ok(())
        })()),
        _ => None,
    }
}

fn load_bridge_endpoint() -> Result<BridgeEndpoint, String> {
    let app_data = default_app_data_dir()?;
    let path: PathBuf = bridge_config_path(&app_data);
    let raw = std::fs::read_to_string(&path).map_err(|_| {
        "KinetixDM desktop app is not running (bridge config not found)".to_string()
    })?;
    serde_json::from_str::<BridgeEndpoint>(&raw)
        .map_err(|e| format!("Invalid KinetixDM bridge configuration: {e}"))
}

fn forward_to_desktop_app(message: BrowserMessage) -> BrowserResponse {
    let endpoint = match load_bridge_endpoint() {
        Ok(ep) => ep,
        Err(err) => return BrowserResponse::err(err),
    };
    let addr = SocketAddr::from(([127, 0, 0, 1], endpoint.port));
    let mut stream = match TcpStream::connect_timeout(&addr, CONNECT_TIMEOUT) {
        Ok(s) => s,
        Err(_) => {
            return BrowserResponse::err(
                "Could not connect to KinetixDM desktop app. Please launch KinetixDM first.",
            );
        }
    };
    let _ = stream.set_read_timeout(Some(IO_TIMEOUT));
    let _ = stream.set_write_timeout(Some(IO_TIMEOUT));

    let envelope = BridgeEnvelope {
        token: endpoint.token,
        message,
    };
    if let Err(err) = write_length_prefixed_json(&mut stream, &envelope) {
        return BrowserResponse::err(format!("Failed sending request to KinetixDM: {err}"));
    }
    match read_length_prefixed_json::<_, BrowserResponse>(&mut stream, MAX_NATIVE_MESSAGE_BYTES) {
        Ok(Some(resp)) => resp,
        Ok(None) => BrowserResponse::err("KinetixDM closed the bridge connection without replying"),
        Err(err) => BrowserResponse::err(format!("Invalid response from KinetixDM: {err}")),
    }
}

fn run_native_messaging_loop() -> Result<(), String> {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut reader = BufReader::new(stdin.lock());
    let mut writer = stdout.lock();

    while let Some(message) =
        read_length_prefixed_json::<_, BrowserMessage>(&mut reader, MAX_NATIVE_MESSAGE_BYTES)?
    {
        let response = forward_to_desktop_app(message);
        write_length_prefixed_json(&mut writer, &response)?;
    }
    Ok(())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(cli_result) = run_cli(&args) {
        if let Err(err) = cli_result {
            eprintln!("KinetixDM-host error: {err}");
            std::process::exit(1);
        }
        return;
    }

    if let Err(err) = run_native_messaging_loop() {
        let mut stdout = io::stdout().lock();
        let _ = write_length_prefixed_json(&mut stdout, &BrowserResponse::err(err));
        std::process::exit(1);
    }
}
