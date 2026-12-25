//! Los servidores de este PC: crear, listar y borrar.
use crate::{
    ajustes::{Ajustes, Red, Rendimiento},
    cliente,
    configuracion::{Configuracion, Valor},
    equipo::{self, Distancias, Equipo},
    rutas,
};
use std::{
    fs, io,
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Debug)]
pub struct Servidor {
    pub id: String,
    pub carpeta: PathBuf,
    /// `Err` si `majestic.toml` está roto: se enseña, no se esconde.
    pub ajustes: Result<Ajustes, String>,
}

impl Servidor {
    pub fn nombre(&self) -> &str {
        self.ajustes.as_ref().map_or(&self.id, |a| &a.nombre)
    }
}

/// Lo que se elige al crear uno.
#[derive(Clone, Debug)]
pub struct Nuevo {
    pub nombre: String,
    /// Vacía: al azar.
    pub semilla: String,
    pub modo_juego: String,
    pub dificultad: String,
    pub jugadores: u32,
    pub puerto: u16,
    /// Solo cuentas de Minecraft compradas.
    pub cuentas: bool,
    /// Que entren también desde móviles y Windows con Bedrock.
    pub bedrock: bool,
    pub puerto_bedrock: u16,
    pub rendimiento: Rendimiento,
    /// `None`: las que le van a este PC en ese modo.
    pub distancias: Option<Distancias>,
    /// Nivel de compresión de la red, de 0 a 9.
    pub compresion: u8,
    pub abrir_router: bool,
}

impl Default for Nuevo {
    fn default() -> Self {
        Self {
            nombre: "Mi servidor".into(),
            semilla: String::new(),
            modo_juego: "survival".into(),
            dificultad: "normal".into(),
            jugadores: 20,
            puerto: 25565,
            cuentas: true,
            bedrock: false,
            puerto_bedrock: 19132,
            rendimiento: Rendimiento::default(),
            distancias: None,
            compresion: 4,
            abrir_router: false,
        }
    }
}

/// Todos, por fecha de creación.
pub fn listar() -> Vec<Servidor> {
    let mut lista: Vec<Servidor> = fs::read_dir(rutas::servidores())
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let id = e.file_name().into_string().ok()?;
            if !rutas::id_valido(&id) {
                return None;
            }
            let ajustes = match Ajustes::leer(&e.path()) {
                Ok(Some(a)) => Ok(a),
                Ok(None) => return None,
                Err(e) => Err(e.to_string()),
            };
            Some(Servidor { id, carpeta: e.path(), ajustes })
        })
        .collect();
    lista.sort_by_key(|s| (s.ajustes.as_ref().map_or(0, |a| a.creado), s.id.clone()));
    lista
}

pub fn crear(nuevo: &Nuevo, equipo: &Equipo) -> io::Result<String> {
    let id = rutas::id_para(&nuevo.nombre, |id| rutas::servidor(id).exists());
    let carpeta = rutas::servidor(&id);
    fs::create_dir_all(rutas::servidores())?;
    // Falla si ya existe: nunca se escribe encima de otro servidor.
    fs::create_dir(&carpeta)?;
    let hecho = (|| {
        let mut c = Configuracion::nueva(&carpeta);
        let distancias = nuevo.distancias.unwrap_or_else(|| equipo::distancias(nuevo.rendimiento.modo, equipo));
        let distancia = |d: u8| Valor::Entero(d.into());
        let valores = [
            ("default_gamemode", Valor::Texto(nuevo.modo_juego.clone())),
            ("default_difficulty", Valor::Texto(nuevo.dificultad.clone())),
            ("networking.java.address", Valor::Texto(format!("0.0.0.0:{}", nuevo.puerto))),
            ("networking.java.online_mode", Valor::Si(nuevo.cuentas)),
            ("networking.java.max_players", Valor::Entero(nuevo.jugadores.into())),
            ("networking.java.view_distance", distancia(distancias.vista)),
            ("networking.java.simulation_distance", distancia(distancias.simulacion)),
            ("networking.java.motd", Valor::Texto(nuevo.nombre.trim().to_string())),
            ("networking.java.compression.level", Valor::Entero(nuevo.compresion.into())),
            ("networking.bedrock.enabled", Valor::Si(nuevo.bedrock)),
            ("networking.bedrock.nethernet.address", Valor::Texto(format!("0.0.0.0:{}", nuevo.puerto_bedrock))),
            ("networking.bedrock.online_mode", Valor::Si(nuevo.cuentas)),
            ("networking.bedrock.compression.level", Valor::Entero(nuevo.compresion.into())),
            // Una cuenta de Bedrock puede llamarse como una de Java: con el punto no se confunden.
            ("networking.bedrock.username_prefix", Valor::Texto(".".into())),
            ("networking.bedrock.max_players", Valor::Entero(nuevo.jugadores.into())),
            ("networking.bedrock.view_distance", distancia(distancias.vista)),
            ("networking.bedrock.simulation_distance", distancia(distancias.simulacion)),
            ("networking.bedrock.motd", Valor::Texto(nuevo.nombre.trim().to_string())),
        ];
        for (clave, valor) in valores {
            c.poner(clave, valor).map_err(io::Error::other)?;
        }
        if !nuevo.semilla.trim().is_empty() {
            c.poner("seed", Valor::Texto(nuevo.semilla.trim().to_string())).map_err(io::Error::other)?;
        }
        c.guardar()?;
        Ajustes {
            nombre: nuevo.nombre.clone(),
            creado: SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs()),
            rendimiento: nuevo.rendimiento.clone(),
            red: Red { abrir_router: nuevo.abrir_router },
            ..Ajustes::default()
        }
        .guardar(&carpeta)
    })();
    if hecho.is_err() {
        let _ = fs::remove_dir_all(&carpeta);
    }
    hecho.map(|()| id)
}

/// Los puertos de Java y de Bedrock que no use ya otro servidor de Majestic Host.
pub fn puertos_para_uno_nuevo() -> (u16, u16) {
    let usados: Vec<_> = listar()
        .iter()
        .filter_map(|s| Configuracion::leer(&s.carpeta).ok())
        .map(|c| (c.direccion_java().map(|d| d.port()), c.direccion_bedrock().map(|d| d.port())))
        .collect();
    let libre = |desde: u16, usado: &dyn Fn(u16) -> bool| (desde..=desde + 100).find(|p| !usado(*p)).unwrap_or(desde);
    (
        libre(25565, &|p| usados.iter().any(|(java, _)| *java == Some(p))),
        libre(19132, &|p| usados.iter().any(|(_, bedrock)| *bedrock == Some(p))),
    )
}

/// Borra un servidor apagado, con su mundo. Sus copias se quedan salvo que se pida.
pub fn borrar(id: &str, copias: bool) -> io::Result<()> {
    if !rutas::id_valido(id) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "ese servidor no existe"));
    }
    if cliente::hay_guardian(id) {
        return Err(io::Error::new(io::ErrorKind::ResourceBusy, "apágalo antes de borrarlo"));
    }
    fs::remove_dir_all(rutas::servidor(id))?;
    if copias && rutas::copias(id).exists() {
        fs::remove_dir_all(rutas::copias(id))?;
    }
    Ok(())
}
