//! Hablar con el guardián de un servidor desde un panel, Majestic Launcher o la línea de comandos.
use crate::{
    protocolo::{Aviso, Direccion, Orden},
    rutas, sistema,
};
use std::{
    ffi::OsStr,
    fs, io,
    io::{BufRead, BufReader, Write},
    net::{Ipv4Addr, Shutdown, TcpStream},
    path::Path,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

/// Una conexión con el guardián. Al soltarla se cierra; el servidor sigue.
pub struct Conexion {
    salida: TcpStream,
}

impl Conexion {
    /// Conecta con el guardián que haya. `avisos` recibe cada aviso en un hilo aparte y `None` cuando se corta.
    pub fn abrir(id: &str, lineas: usize, mut avisos: impl FnMut(Option<Aviso>) + Send + 'static) -> io::Result<Self> {
        let direccion = Direccion::leer(&rutas::servidor(id))
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "el servidor no tiene guardián"))?;
        let conexion =
            TcpStream::connect_timeout(&(Ipv4Addr::LOCALHOST, direccion.puerto).into(), Duration::from_secs(2))?;
        conexion.set_nodelay(true)?;
        // En Windows cada copia guarda su propia espera: la de leer va en la que lee y la de escribir en la que escribe.
        conexion.set_read_timeout(Some(Duration::from_secs(5)))?;
        let mut yo = Self { salida: conexion.try_clone()? };
        yo.salida.set_write_timeout(Some(Duration::from_secs(5)))?;
        yo.mandar(&Orden::Entrar { clave: direccion.clave, lineas })?;
        // Quien contesta puede no ser el guardián: tras un apagón, otro programa puede tener ese puerto.
        let mut entrada = BufReader::new(conexion);
        let mut linea = String::new();
        entrada.read_line(&mut linea)?;
        if !matches!(serde_json::from_str(&linea), Ok(Aviso::Dentro { .. })) {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "no contesta el guardián"));
        }
        entrada.get_ref().set_read_timeout(None)?;
        thread::spawn(move || {
            loop {
                linea.clear();
                match entrada.read_line(&mut linea) {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {}
                }
                // Un aviso que esta versión no conoce se salta.
                if let Ok(aviso) = serde_json::from_str(&linea) {
                    avisos(Some(aviso));
                }
            }
            avisos(None);
        });
        Ok(yo)
    }

    pub fn mandar(&mut self, orden: &Orden) -> io::Result<()> {
        let mut texto = serde_json::to_vec(orden)?;
        texto.push(b'\n');
        self.salida.write_all(&texto)
    }
}

impl Drop for Conexion {
    fn drop(&mut self) {
        let _ = self.salida.shutdown(Shutdown::Both);
    }
}

/// Si el servidor tiene un guardián vivo.
pub fn hay_guardian(id: &str) -> bool {
    // El candado no miente: el sistema lo suelta si el guardián muere, aunque `guardian.json` se quede.
    fs::File::options().write(true).open(rutas::servidor(id).join("guardian.lock")).is_ok_and(|f| f.try_lock().is_err())
}

/// Cierra el guardián de un servidor apagado, para poder tocar su carpeta. Si está encendido, no hace nada y lo dice.
pub fn soltar(id: &str) -> io::Result<()> {
    if !hay_guardian(id) {
        return Ok(());
    }
    let (tx, rx) = std::sync::mpsc::channel();
    if let Ok(mut conexion) = Conexion::abrir(id, 0, move |aviso| drop(tx.send(aviso))) {
        while let Ok(Some(aviso)) = rx.recv_timeout(Duration::from_secs(5)) {
            if let Aviso::Estado { estado } = aviso {
                if estado.vivo() {
                    return Err(io::Error::new(io::ErrorKind::ResourceBusy, "apágalo antes"));
                }
                conexion.mandar(&Orden::Salir)?;
                break;
            }
        }
    }
    esperar_sin_guardian(id, Duration::from_secs(10))
}

/// Espera a que no quede guardián: ya ha guardado, apagado y soltado la carpeta.
pub fn esperar_sin_guardian(id: &str, cuanto: Duration) -> io::Result<()> {
    let limite = Instant::now() + cuanto;
    while hay_guardian(id) {
        if Instant::now() > limite {
            return Err(io::Error::new(io::ErrorKind::TimedOut, "el servidor tarda demasiado en apagarse"));
        }
        thread::sleep(Duration::from_millis(50));
    }
    Ok(())
}

/// Abre un guardián para el servidor si no lo hay y espera a que conteste. `programa` es quien entiende
/// `guardian <id>`: el propio Majestic Host o `majestic-host-cli`.
pub fn asegurar_guardian(id: &str, programa: &Path) -> io::Result<()> {
    if !hay_guardian(id) {
        let mut orden = Command::new(programa);
        orden
            .args([OsStr::new("guardian"), OsStr::new(id)])
            .env(rutas::VARIABLE_DATOS, rutas::datos())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        sistema::suelto(&mut orden);
        sistema::olvidar(orden.spawn()?);
    }
    let limite = Instant::now() + Duration::from_secs(15);
    loop {
        match Conexion::abrir(id, 0, |_| {}) {
            Ok(_) => return Ok(()),
            Err(e) if Instant::now() > limite => {
                return Err(io::Error::new(e.kind(), format!("el guardián no arranca: {e}")));
            }
            Err(_) => thread::sleep(Duration::from_millis(50)),
        }
    }
}
