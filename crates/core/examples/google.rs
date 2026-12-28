//! Пробний Google для перевірки вікна без справжнього акаунта:
//!   cargo run -p lumenis-core --example google
//!   LUMENIS_GOOGLE=http://127.0.0.1:8765 npm start
//! Дані живуть, доки працює сервер.

#[path = "../tests/google/mod.rs"]
mod google;

fn main() {
    let google = google::Google::start(8765);
    println!("Пробний Google: {}", google.url);
    loop {
        std::thread::park();
    }
}
