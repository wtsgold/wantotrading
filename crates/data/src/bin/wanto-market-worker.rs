//! Headless public-data worker for the independently hosted web application.
//! It never initializes a desktop window, user workspace, scripts or credentials.
fn main() {
    let mut args = std::env::args().skip(1);
    let first = args.next();
    let dir = if first.as_deref() == Some("--market-data-worker") {
        args.next()
    } else {
        first
    };
    let Some(dir) = dir.filter(|_| args.next().is_none()) else {
        eprintln!("Usage: wanto-market-worker [--market-data-worker] <cache-directory>");
        std::process::exit(2);
    };
    if let Err(error) = opentern_data::research::run_stdio(std::path::Path::new(&dir)) {
        eprintln!("Public market worker failed: {error}");
        std::process::exit(1);
    }
}
