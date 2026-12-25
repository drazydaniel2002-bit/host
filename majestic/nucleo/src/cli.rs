//! La línea de comandos. El panel la usa también para su `guardian <id>`.
use crate::{
    ajustes::Modo,
    cliente::{self, Conexion},
    configuracion::{Configuracion, SECCIONES},
    copias, equipo,
    equipo::Equipo,
    guardian, motor, mundos,
    protocolo::{Aviso, Estado, EstadoCopia, Linea, Orden},
    rutas,
    servidores::{self, Nuevo},
    tareas,
};
use std::{
    env, io,
    io::{BufRead, IsTerminal, Write},
    process::ExitCode,
    sync::mpsc::{Receiver, RecvTimeoutError, channel},
    thread,
    time::{Duration, Instant},
};

const AYUDA: &str = "\
Majestic Host: servidores de Minecraft con todo tu PC.

  lista                          los servidores que hay
  crear <nombre> [opciones]      uno nuevo
      --puerto N   --jugadores N   --semilla TEXTO   --modo survival|creative|adventure
      --dificultad peaceful|easy|normal|hard   --para dedicado|compartido|ligero
      --sin-cuentas   --bedrock
  encender <id>                  lo enciende y espera a que se pueda entrar
  apagar <id>                    guarda el mundo y lo apaga
  reiniciar <id>
  forzar <id>                    lo mata sin guardar, si no responde
  estado <id>
  consola <id>                   lo que va diciendo; lo que escribas se manda como comando
  comando <id> <comando>
  config <id> [clave [valor]]    enseña o cambia una opción (sin clave, todas)
  copiar <id> [nota]             una copia del mundo ahora
  copias <id>
  restaurar <id> <archivo>       vuelve a una copia (apagado)
  mundo <id> <carpeta>           trae un mundo que ya tienes y lo deja puesto (apagado)
  borrar <id> --de-verdad        borra el servidor y su mundo (las copias se quedan)
  motor [bajar]                  la versión del motor, o la baja
  equipo                         lo que tiene este PC y cómo se reparte
";

pub fn ejecutar(argumentos: &[String]) -> ExitCode {
    let mut a = argumentos.iter().map(String::as_str);
    let orden = a.next().unwrap_or("ayuda");
    let resto: Vec<&str> = a.collect();
    match hacer(orden, &resto) {
        Ok(()) => ExitCode::SUCCESS,
        // `majestic-host-cli config x | head`: quien leía se ha ido.
        Err(e) if e.kind() == io::ErrorKind::BrokenPipe => ExitCode::SUCCESS,
        Err(e) => {
            let _ = writeln!(io::stderr(), "Error: {e}");
            ExitCode::FAILURE
        }
    }
}

fn hacer(orden: &str, resto: &[&str]) -> io::Result<()> {
    let mut salida = io::stdout().lock();
    match (orden, resto) {
        ("ayuda" | "--help" | "-h", _) => salida.write_all(AYUDA.as_bytes()),
        ("version" | "--version", _) => writeln!(salida, "Majestic Host {}", crate::VERSION),
        ("guardian", [id]) => {
            drop(salida);
            guardian::llevar(id)
        }
        ("lista", _) => {
            for s in servidores::listar() {
                let estado = if cliente::hay_guardian(&s.id) { "encendido" } else { "apagado" };
                match &s.ajustes {
                    Ok(a) => writeln!(salida, "{:<24} {estado:<10} {}", s.id, a.nombre)?,
                    Err(e) => writeln!(salida, "{:<24} {estado:<10} ajustes rotos: {e}", s.id)?,
                }
            }
            Ok(())
        }
        ("crear", [nombre, opciones @ ..]) => {
            let nuevo = nuevo(nombre, opciones)?;
            let id = servidores::crear(&nuevo, &Equipo::leer(&rutas::datos()))?;
            writeln!(salida, "{id}")
        }
        ("encender", [id]) => {
            drop(salida);
            encender(&servidor(id)?)
        }
        ("apagar", [id]) => {
            drop(salida);
            let id = servidor(id)?;
            if !cliente::hay_guardian(&id) {
                return Ok(());
            }
            let (mut conexion, avisos) = conectar(&id, 0)?;
            conexion.mandar(&Orden::Apagar)?;
            esperar(&avisos, Duration::from_secs(300), |a| match a {
                Aviso::Estado { estado: Estado::Apagado | Estado::Caido { reintento_s: 0, .. } } => Some(Ok(())),
                _ => None,
            })
        }
        ("reiniciar", [id]) => ordenar(id, &Orden::Reiniciar),
        ("forzar", [id]) => ordenar(id, &Orden::Forzar),
        ("comando", [id, comando @ ..]) if !comando.is_empty() => {
            ordenar(id, &Orden::Comando { texto: comando.join(" ") })
        }
        ("estado", [id]) => {
            let id = servidor(id)?;
            if !cliente::hay_guardian(&id) {
                return writeln!(salida, "apagado");
            }
            let (_conexion, avisos) = conectar(&id, 0)?;
            let limite = Instant::now() + Duration::from_secs(3);
            let (mut estado, mut medida, mut gente) = (None, None, None);
            while Instant::now() < limite && (medida.is_none() || gente.is_none()) {
                match avisos.recv_timeout(Duration::from_millis(1500)) {
                    Ok(Some(Aviso::Estado { estado: e })) => {
                        let seguir = e.encendido();
                        estado = Some(e);
                        if !seguir {
                            break;
                        }
                    }
                    Ok(Some(Aviso::Medida { medida: m })) => medida = Some(m),
                    Ok(Some(Aviso::Jugadores { jugadores })) => gente = Some(jugadores),
                    Ok(Some(_)) => {}
                    Ok(None) | Err(_) => break,
                }
            }
            match estado {
                None | Some(Estado::Apagado) => writeln!(salida, "apagado")?,
                Some(Estado::Arrancando) => writeln!(salida, "arrancando")?,
                Some(Estado::Apagando) => writeln!(salida, "apagando")?,
                Some(Estado::Encendido { desde }) => {
                    writeln!(salida, "encendido desde las {}", tareas::hora_local(desde))?;
                }
                Some(Estado::Caido { motivo, .. }) => writeln!(salida, "caído: {motivo}")?,
            }
            if let Some(m) = medida {
                writeln!(
                    salida,
                    "{:.1} TPS · {:.2} ms por tick (peor {:.1}) · {} jugadores · {} chunks · {} entidades · {} MB · \
                     {:.0} % del procesador",
                    m.tps,
                    m.mspt,
                    m.mspt_max,
                    m.jugadores,
                    m.chunks,
                    m.entidades,
                    m.memoria >> 20,
                    m.cpu
                )?;
            }
            for j in gente.iter().flatten() {
                writeln!(salida, "  {} ({} ms, {})", j.nombre, j.ping, j.mundo)?;
            }
            Ok(())
        }
        ("consola", [id]) => {
            drop(salida);
            consola(&servidor(id)?)
        }
        ("config", [id, quizas @ ..]) => {
            let mut c = Configuracion::leer(&rutas::servidor(&servidor(id)?))?;
            match quizas {
                [] => {
                    for seccion in SECCIONES {
                        writeln!(salida, "\n# {}", seccion.nombre)?;
                        for o in seccion.opciones {
                            let valor = c.valor(o.clave).map(|v| o.mostrar(&v)).unwrap_or_default();
                            writeln!(salida, "{} = {valor}  # {}", o.clave, o.nombre)?;
                        }
                    }
                    Ok(())
                }
                [clave] => writeln!(salida, "{}", c.valor(clave).map(|v| v.texto()).unwrap_or_default()),
                [clave, valor @ ..] => {
                    c.poner_texto(clave, &valor.join(" ")).map_err(malo)?;
                    c.comprobar().map_err(malo)?;
                    c.guardar()?;
                    if cliente::hay_guardian(id) {
                        writeln!(salida, "Guardado: se nota al reiniciar el servidor.")?;
                    }
                    Ok(())
                }
            }
        }
        ("copiar", [id, nota @ ..]) => {
            let id = servidor(id)?;
            asegurar(&id)?;
            let (mut conexion, avisos) = conectar(&id, 0)?;
            conexion.mandar(&Orden::Copiar { nota: nota.join(" ") })?;
            let (archivo, bytes) = esperar(&avisos, Duration::from_secs(3600), |a| match a {
                Aviso::Copia { copia: EstadoCopia::Hecha { archivo, bytes } } => Some(Ok((archivo, bytes))),
                Aviso::Copia { copia: EstadoCopia::Fallo { texto } } | Aviso::Error { texto } => Some(Err(malo(texto))),
                _ => None,
            })?;
            writeln!(salida, "{archivo} ({} MB)", bytes >> 20)
        }
        ("copias", [id]) => {
            for c in copias::listar(&copias::carpeta(&servidor(id)?)) {
                writeln!(salida, "{}  {}  {} MB  {}", c.nombre(), c.cuando, c.bytes >> 20, c.nota)?;
            }
            Ok(())
        }
        ("restaurar", [id, archivo]) => {
            let id = servidor(id)?;
            let copia = copias::listar(&copias::carpeta(&id))
                .into_iter()
                .find(|c| c.nombre() == *archivo)
                .ok_or_else(|| malo("esa copia no existe"))?;
            cliente::soltar(&id)?;
            copias::restaurar(&copia.archivo, &rutas::servidor(&id))
        }
        ("borrar", [id, "--de-verdad"]) => {
            let id = servidor(id)?;
            cliente::soltar(&id)?;
            servidores::borrar(&id, false)
        }
        ("mundo", [id, carpeta]) => {
            let id = servidor(id)?;
            cliente::soltar(&id)?;
            let nombre = mundos::importar(carpeta.as_ref(), &rutas::servidor(&id), |_, _| true)?;
            writeln!(salida, "{nombre}")
        }
        ("borrar", [_]) => Err(malo("se borra también el mundo: repítelo con --de-verdad")),
        ("motor", ["bajar"]) => {
            let ficha = motor::publicada().map_err(malo)?;
            let equipo = Equipo::leer(&rutas::datos());
            let avisar = io::stderr().is_terminal();
            motor::instalar(&ficha, equipo.avx2, |hecho, total| {
                if avisar {
                    let _ = write!(io::stderr(), "\r{} de {} MB", hecho >> 20, total >> 20);
                }
                true
            })
            .map_err(malo)?;
            writeln!(salida, "Motor {} instalado", ficha.version)
        }
        ("motor", []) => match motor::localizar(Equipo::leer(&rutas::datos()).avx2) {
            Some(m) => writeln!(salida, "{}", m.ruta.display()),
            None => Err(malo("no hay motor en este PC: majestic-host-cli motor bajar")),
        },
        ("equipo", _) => {
            let e = Equipo::leer(&rutas::datos());
            writeln!(salida, "{e:#?}")?;
            for modo in [Modo::Dedicado, Modo::Compartido, Modo::Ligero] {
                let r = equipo::reparto(&crate::ajustes::Rendimiento { modo, ..Default::default() }, &e);
                writeln!(salida, "{modo:?}: {r:?} {:?}", equipo::distancias(modo, &e))?;
            }
            Ok(())
        }
        _ => Err(malo(format!("no entiendo «{orden}»; mira majestic-host-cli ayuda"))),
    }
}

fn malo(texto: impl Into<Box<dyn std::error::Error + Send + Sync>>) -> io::Error {
    io::Error::other(texto)
}

/// El id si ese servidor existe.
fn servidor(id: &str) -> io::Result<String> {
    if rutas::id_valido(id) && rutas::servidor(id).join(crate::ajustes::ARCHIVO).is_file() {
        Ok(id.to_string())
    } else {
        Err(malo(format!("no hay ningún servidor «{id}»; mira majestic-host-cli lista")))
    }
}

fn nuevo(nombre: &str, opciones: &[&str]) -> io::Result<Nuevo> {
    let mut n = Nuevo { nombre: nombre.to_string(), puerto: servidores::puerto_para_uno_nuevo(), ..Nuevo::default() };
    let mut o = opciones.iter();
    while let Some(opcion) = o.next() {
        let mut valor =
            || o.next().map(|v| (*v).to_string()).ok_or_else(|| malo(format!("falta el valor de {opcion}")));
        let numero = |v: String| v.parse::<u32>().map_err(|_| malo(format!("{opcion}: «{v}» no es un número")));
        match *opcion {
            "--puerto" => {
                n.puerto = numero(valor()?)?
                    .try_into()
                    .ok()
                    .filter(|p| *p > 0)
                    .ok_or_else(|| malo("el puerto va de 1 a 65535"))?;
            }
            "--jugadores" => n.jugadores = numero(valor()?)?,
            "--semilla" => n.semilla = valor()?,
            "--modo" => n.modo_juego = valor()?,
            "--dificultad" => n.dificultad = valor()?,
            "--sin-cuentas" => n.cuentas = false,
            "--bedrock" => n.bedrock = true,
            "--para" => {
                n.rendimiento = match valor()?.as_str() {
                    "dedicado" => Modo::Dedicado,
                    "compartido" => Modo::Compartido,
                    "ligero" => Modo::Ligero,
                    otro => return Err(malo(format!("--para: «{otro}» no es dedicado, compartido ni ligero"))),
                }
            }
            otra => return Err(malo(format!("no entiendo {otra}"))),
        }
    }
    Ok(n)
}

fn asegurar(id: &str) -> io::Result<()> {
    cliente::asegurar_guardian(id, &env::current_exe()?)
}

fn conectar(id: &str, lineas: usize) -> io::Result<(Conexion, Receiver<Option<Aviso>>)> {
    let (tx, rx) = channel();
    let conexion = Conexion::abrir(id, lineas, move |aviso| {
        let _ = tx.send(aviso);
    })?;
    Ok((conexion, rx))
}

fn ordenar(id: &str, orden: &Orden) -> io::Result<()> {
    let id = servidor(id)?;
    if !cliente::hay_guardian(&id) {
        return Err(malo("está apagado"));
    }
    let (mut conexion, avisos) = conectar(&id, 0)?;
    conexion.mandar(orden)?;
    // Si no se puede, el guardián lo dice enseguida.
    let limite = Instant::now() + Duration::from_millis(300);
    while let Ok(Some(aviso)) = avisos.recv_timeout(limite.saturating_duration_since(Instant::now())) {
        if let Aviso::Error { texto } = aviso {
            return Err(malo(texto));
        }
    }
    Ok(())
}

/// Espera el aviso que interesa.
fn esperar<T>(
    avisos: &Receiver<Option<Aviso>>,
    cuanto: Duration,
    mut mira: impl FnMut(Aviso) -> Option<io::Result<T>>,
) -> io::Result<T> {
    let limite = Instant::now() + cuanto;
    loop {
        match avisos.recv_timeout(limite.saturating_duration_since(Instant::now())) {
            Ok(Some(aviso)) => {
                if let Some(resultado) = mira(aviso) {
                    return resultado;
                }
            }
            Ok(None) | Err(RecvTimeoutError::Disconnected) => return Err(malo("el guardián se ha cerrado")),
            Err(RecvTimeoutError::Timeout) => return Err(malo("tarda demasiado")),
        }
    }
}

fn encender(id: &str) -> io::Result<()> {
    asegurar(id)?;
    let (mut conexion, avisos) = conectar(id, 0)?;
    conexion.mandar(&Orden::Encender)?;
    let mut arrancando = false;
    esperar(&avisos, Duration::from_secs(600), |a| match a {
        Aviso::Estado { estado: Estado::Arrancando } => {
            arrancando = true;
            None
        }
        Aviso::Estado { estado: Estado::Encendido { .. } } => Some(Ok(())),
        // El primer estado es el de antes de encender.
        Aviso::Estado { estado: Estado::Caido { motivo, .. } } => Some(Err(malo(motivo))),
        Aviso::Estado { estado: Estado::Apagado } if arrancando => Some(Err(malo("se apagó al arrancar"))),
        Aviso::Error { texto } => Some(Err(malo(texto))),
        _ => None,
    })
}

fn consola(id: &str) -> io::Result<()> {
    if !cliente::hay_guardian(id) {
        return Err(malo("está apagado"));
    }
    let (mut conexion, avisos) = conectar(id, 200)?;
    let colores = io::stdout().is_terminal();
    thread::spawn(move || {
        for linea in io::stdin().lock().lines() {
            let Ok(texto) = linea else { break };
            if !texto.trim().is_empty() && conexion.mandar(&Orden::Comando { texto }).is_err() {
                break;
            }
        }
        // Sin teclado (un programa que solo mira) se sigue leyendo.
        loop {
            thread::park();
        }
    });
    while let Ok(Some(aviso)) = avisos.recv() {
        if let Aviso::Linea { linea: Linea { texto, .. } } = aviso {
            let texto = if colores { texto } else { guardian::sin_colores(&texto) };
            writeln!(io::stdout(), "{texto}")?;
        }
    }
    Ok(())
}
