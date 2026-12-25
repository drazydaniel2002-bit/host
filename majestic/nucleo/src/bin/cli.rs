//! Majestic Host por la consola: para PCs sin escritorio, para programarlo y para las pruebas.
fn main() -> std::process::ExitCode {
    majestic_host_nucleo::cli::ejecutar(&std::env::args().skip(1).collect::<Vec<_>>())
}
