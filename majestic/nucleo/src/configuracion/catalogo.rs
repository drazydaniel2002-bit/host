//! Todas las opciones del motor, en español y por temas. El panel y la consola las sacan de aquí; una prueba comprueba
//! que no falta ninguna de las que escribe el motor.
use super::Valor;
use std::net::{IpAddr, SocketAddr};

/// Qué se puede poner en una opción.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tipo {
    SiNo,
    Entero {
        min: i64,
        max: i64,
        unidad: &'static str,
    },
    Decimal {
        min: f64,
        max: f64,
        unidad: &'static str,
    },
    Texto,
    /// Con saltos de línea, que se escriben `\n`.
    Parrafo,
    /// No se enseña entero.
    Secreto,
    /// Un nombre de carpeta, sin rutas.
    Carpeta,
    /// IP y puerto.
    Direccion,
    Ip,
    /// Textos separados por comas.
    Lista,
    /// Valor del archivo y cómo se llama.
    Eleccion(&'static [(&'static str, &'static str)]),
    Numero(&'static [(i64, &'static str)]),
}

#[derive(Clone, Copy, Debug)]
pub struct Opcion {
    /// Como está en `pumpkin.toml`, con puntos.
    pub clave: &'static str,
    pub nombre: &'static str,
    pub ayuda: &'static str,
    pub tipo: Tipo,
    /// Puede faltar en el archivo; vacía, se quita.
    pub opcional: bool,
    /// Para quien sabe lo que busca: el panel la guarda bajo «Avanzado».
    pub avanzada: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct Seccion {
    pub id: &'static str,
    pub nombre: &'static str,
    pub ayuda: &'static str,
    pub opciones: &'static [Opcion],
}

/// Opciones que tiene cada comando, cada plugin o cada enlace que se añada.
#[derive(Clone, Copy, Debug)]
pub struct Mapa {
    pub clave: &'static str,
    pub seccion: &'static str,
    pub nombre: &'static str,
    pub ayuda: &'static str,
    /// Lo que hay que escribir para añadir uno.
    pub nuevo: &'static str,
    /// Con una sola opción de clave vacía, el valor va directo (`Discord = "https://…"`).
    pub campos: &'static [Opcion],
}

const fn opcion_de(clave: &'static str, nombre: &'static str, tipo: Tipo, ayuda: &'static str) -> Opcion {
    Opcion { clave, nombre, ayuda, tipo, opcional: false, avanzada: false }
}

const fn si(clave: &'static str, nombre: &'static str, ayuda: &'static str) -> Opcion {
    opcion_de(clave, nombre, Tipo::SiNo, ayuda)
}

const fn texto(clave: &'static str, nombre: &'static str, ayuda: &'static str) -> Opcion {
    opcion_de(clave, nombre, Tipo::Texto, ayuda)
}

const fn lista(clave: &'static str, nombre: &'static str, ayuda: &'static str) -> Opcion {
    opcion_de(clave, nombre, Tipo::Lista, ayuda)
}

const fn entero(
    clave: &'static str,
    nombre: &'static str,
    min: i64,
    max: i64,
    unidad: &'static str,
    ayuda: &'static str,
) -> Opcion {
    opcion_de(clave, nombre, Tipo::Entero { min, max, unidad }, ayuda)
}

const fn decimal(
    clave: &'static str,
    nombre: &'static str,
    min: f64,
    max: f64,
    unidad: &'static str,
    ayuda: &'static str,
) -> Opcion {
    opcion_de(clave, nombre, Tipo::Decimal { min, max, unidad }, ayuda)
}

impl Opcion {
    const fn opcional(mut self) -> Self {
        self.opcional = true;
        self
    }

    const fn avanzada(mut self) -> Self {
        self.avanzada = true;
        self
    }

    /// El valor si vale para esta opción, con el tipo que espera el motor.
    pub fn revisar(&self, valor: Valor) -> Result<Valor, String> {
        if self.opcional && matches!(&valor, Valor::Texto(t) if t.trim().is_empty()) {
            return Ok(Valor::Texto(String::new()));
        }
        match (self.tipo, valor) {
            (Tipo::SiNo, v @ Valor::Si(_)) => Ok(v),
            (Tipo::SiNo, _) => Err("tiene que ser sí o no".into()),
            (Tipo::Entero { min, max, .. }, Valor::Entero(v)) => {
                if (min..=max).contains(&v) {
                    Ok(Valor::Entero(v))
                } else if max == i64::MAX {
                    Err(format!("tiene que ser {min} o más"))
                } else {
                    Err(format!("tiene que estar entre {min} y {max}"))
                }
            }
            (Tipo::Entero { .. }, _) => Err("tiene que ser un número entero".into()),
            (Tipo::Decimal { .. }, Valor::Entero(v)) => self.revisar(Valor::Decimal(v as f64)),
            (Tipo::Decimal { min, max, .. }, Valor::Decimal(v)) => {
                if (min..=max).contains(&v) {
                    Ok(Valor::Decimal(v))
                } else {
                    Err(format!("tiene que estar entre {min} y {max}"))
                }
            }
            (Tipo::Decimal { .. }, _) => Err("tiene que ser un número".into()),
            (Tipo::Texto | Tipo::Secreto, Valor::Texto(t)) if t.contains(['\n', '\r']) => {
                Err("tiene que ir en una sola línea".into())
            }
            (Tipo::Texto | Tipo::Secreto | Tipo::Parrafo, v @ Valor::Texto(_)) => Ok(v),
            (Tipo::Carpeta, Valor::Texto(t)) => {
                let t = t.trim();
                let vale = !t.is_empty()
                    && t.len() <= 64
                    && !t.starts_with('.')
                    && !t.ends_with('.')
                    && !t.contains(|c: char| c.is_control() || r#"/\:*?"<>|"#.contains(c));
                if vale {
                    Ok(Valor::Texto(t.into()))
                } else {
                    Err("tiene que ser un nombre de carpeta, sin / ni signos raros".into())
                }
            }
            (Tipo::Direccion, Valor::Texto(t)) => t
                .trim()
                .parse::<SocketAddr>()
                .map(|d| Valor::Texto(d.to_string()))
                .map_err(|_| "tiene que ser una IP y un puerto, como 0.0.0.0:25565".into()),
            (Tipo::Ip, Valor::Texto(t)) => t
                .trim()
                .parse::<IpAddr>()
                .map(|d| Valor::Texto(d.to_string()))
                .map_err(|_| "tiene que ser una IP, como 203.0.113.7".into()),
            (Tipo::Lista, v @ Valor::Lista(_)) => Ok(v),
            (Tipo::Eleccion(opciones), Valor::Texto(t)) => opciones
                .iter()
                .find(|(v, _)| v.eq_ignore_ascii_case(&t))
                .map(|(v, _)| Valor::Texto((*v).into()))
                .ok_or_else(|| {
                    let todas: Vec<_> = opciones.iter().map(|(v, _)| *v).collect();
                    format!("tiene que ser una de: {}", todas.join(", "))
                }),
            (Tipo::Numero(opciones), Valor::Entero(v)) if opciones.iter().any(|(o, _)| *o == v) => Ok(Valor::Entero(v)),
            (Tipo::Numero(opciones), _) => {
                let todas: Vec<_> = opciones.iter().map(|(v, _)| v.to_string()).collect();
                Err(format!("tiene que ser uno de: {}", todas.join(", ")))
            }
            _ => Err("no es del tipo que toca".into()),
        }
    }

    /// Lo escrito a mano, como valor.
    pub fn leer(&self, texto: &str) -> Result<Valor, String> {
        let t = texto.trim();
        let valor = match self.tipo {
            Tipo::SiNo => match t.to_lowercase().as_str() {
                "sí" | "si" | "s" | "true" | "on" | "1" => Valor::Si(true),
                "no" | "n" | "false" | "off" | "0" => Valor::Si(false),
                _ => return Err("tiene que ser sí o no".into()),
            },
            Tipo::Entero { .. } | Tipo::Numero(_) => {
                Valor::Entero(t.parse().map_err(|_| "tiene que ser un número entero".to_string())?)
            }
            Tipo::Decimal { .. } => {
                Valor::Decimal(t.replace(',', ".").parse().map_err(|_| "tiene que ser un número".to_string())?)
            }
            Tipo::Parrafo => Valor::Texto(texto.replace("\\n", "\n")),
            Tipo::Lista => {
                Valor::Lista(texto.split(',').map(|p| p.trim().to_string()).filter(|p| !p.is_empty()).collect())
            }
            // El espacio del final importa en un prefijo.
            Tipo::Texto => Valor::Texto(texto.into()),
            Tipo::Secreto | Tipo::Carpeta | Tipo::Direccion | Tipo::Ip | Tipo::Eleccion(_) => Valor::Texto(t.into()),
        };
        self.revisar(valor)
    }

    /// Como se escribe a mano: [`Self::leer`] lo entiende.
    pub fn escrito(&self, valor: &Valor) -> String {
        match (self.tipo, valor) {
            (Tipo::Parrafo, Valor::Texto(t)) => t.replace('\n', "\\n"),
            _ => valor.texto(),
        }
    }

    /// Como se enseña: los nombres de las elecciones, no lo del archivo.
    pub fn mostrar(&self, valor: &Valor) -> String {
        match (self.tipo, valor) {
            (Tipo::Eleccion(o), Valor::Texto(t)) => {
                o.iter().find(|(v, _)| v == t).map_or_else(|| t.clone(), |(_, n)| (*n).into())
            }
            (Tipo::Numero(o), Valor::Entero(t)) => {
                o.iter().find(|(v, _)| v == t).map_or_else(|| t.to_string(), |(_, n)| (*n).into())
            }
            (Tipo::Secreto, Valor::Texto(t)) if !t.is_empty() => "••••••".into(),
            _ => self.escrito(valor),
        }
    }
}

pub fn opcion(clave: &str) -> Option<&'static Opcion> {
    SECCIONES.iter().flat_map(|s| s.opciones).find(|o| o.clave == clave)
}

const NIVELES: Tipo =
    Tipo::Numero(&[(0, "Todos"), (1, "Moderador"), (2, "Ayudante"), (3, "Administrador"), (4, "Dueño")]);

const MODOS: Tipo = Tipo::Eleccion(&[
    ("Survival", "Supervivencia"),
    ("Creative", "Creativo"),
    ("Adventure", "Aventura"),
    ("Spectator", "Espectador"),
]);

const DIFICULTADES: Tipo =
    Tipo::Eleccion(&[("Peaceful", "Pacífico"), ("Easy", "Fácil"), ("Normal", "Normal"), ("Hard", "Difícil")]);

/// Las que no se tocan desde aquí, y por qué.
pub const GESTIONADAS: &[(&str, &str)] = &[
    ("commands.use_console", "La consola del panel la necesita encendida."),
    ("commands.use_tty", "La consola del panel no es una terminal."),
    ("logging.enabled", "Sin registro no hay consola. Para no ver nada, pon el nivel en «Nada»."),
    ("logging.color", "El panel pone sus colores."),
    ("logging.banner", "El dibujo de la terminal no hace falta en el panel."),
    ("update_checker.enabled", "Las versiones nuevas del motor las da Majestic Host."),
    ("update_checker.notify_ops_on_join", "Las versiones nuevas del motor las da Majestic Host."),
    ("update_checker.connect_timeout", "Las versiones nuevas del motor las da Majestic Host."),
    ("update_checker.read_timeout", "Las versiones nuevas del motor las da Majestic Host."),
    ("resource_pack.bedrock.packs", "Los paquetes de Bedrock llevan muchos datos cada uno: se ponen en pumpkin.toml."),
];

pub const MAPAS: &[Mapa] = &[
    Mapa {
        clave: "commands.overrides",
        seccion: "comandos",
        nombre: "Comando a comando",
        ayuda: "Apaga un comando o cambia quién puede usarlo.",
        nuevo: "Nombre del comando, sin la barra (gamemode)",
        campos: &[
            si("enabled", "Activado", "Apagado, el comando no existe para nadie."),
            opcion_de("permission_level", "Quién puede usarlo", NIVELES, "Vacío: lo de siempre.").opcional(),
        ],
    },
    Mapa {
        clave: "plugins.overrides",
        seccion: "plugins",
        nombre: "Plugin a plugin",
        ayuda: "Permisos y límites de un plugin. Si un plugin pide permisos al abrir, se le dan aquí.",
        nuevo: "Nombre del plugin",
        campos: &[
            si("enabled", "Activado", "Apagado, no se carga."),
            lista("allowed_permissions", "Permisos que se le dan", "Los que pide al abrir; la consola dice cuáles."),
            lista("blocked_permissions", "Permisos que se le quitan", "Aunque los pida."),
            entero("max_memory_mb", "Memoria máxima", 1, 1 << 20, "MB", "Vacío: la general.").opcional(),
            si("allow_unsigned", "Dejarlo sin firma", "Vacío: lo general.").opcional(),
            si("loopback_only", "Solo red de este PC", "Vacío: lo general.").opcional(),
        ],
    },
    Mapa {
        clave: "server_links.custom",
        seccion: "enlaces",
        nombre: "Enlaces tuyos",
        ayuda: "Salen en el menú de pausa con el nombre que les pongas.",
        nuevo: "Nombre del enlace (Discord)",
        campos: &[texto("", "Dirección", "https://…")],
    },
];

pub const SECCIONES: &[Seccion] = &[
    Seccion {
        id: "partida",
        nombre: "Partida",
        ayuda: "Lo que nota quien entra a jugar.",
        opciones: &[
            opcion_de(
                "networking.java.motd",
                "Descripción",
                Tipo::Parrafo,
                "Lo que sale en la lista de servidores. \\n pasa a la segunda línea.",
            ),
            entero(
                "networking.java.max_players",
                "Jugadores a la vez",
                0,
                100_000,
                "",
                "Con 0 no hay tope. Los operadores que se marquen entran aunque esté lleno.",
            ),
            opcion_de("default_gamemode", "Modo de juego", MODOS, "El de quien entra por primera vez."),
            si(
                "force_gamemode",
                "Volver al modo de juego al entrar",
                "Cada vez que alguien entra se le pone el modo de arriba.",
            ),
            opcion_de("default_difficulty", "Dificultad", DIFICULTADES, "La del mundo al crearlo."),
            si("hardcore", "Extremo", "Quien muere se queda de espectador."),
            si(
                "allow_flight",
                "Dejar volar en supervivencia",
                "Apagado, se echa a quien flota. Enciéndelo si algún mod o plugin hace volar.",
            ),
            entero(
                "spawn_protection",
                "Zona protegida del inicio",
                0,
                10_000,
                "bloques",
                "Alrededor del punto de inicio solo construyen los operadores. Con 0 se apaga.",
            ),
            si("white_list", "Lista blanca", "Solo entran los que estén en la lista."),
            si(
                "enforce_whitelist",
                "Echar a quien no esté en la lista",
                "Al encender la lista blanca, echa a los que ya estaban dentro y no están en ella.",
            ),
            si(
                "networking.java.online_mode",
                "Solo cuentas de Minecraft",
                "Comprueba cada cuenta con Mojang. Apagado, cualquiera puede entrar con el nombre de otro: usa la lista \
                 blanca o un plugin de contraseñas.",
            ),
            si("use_favicon", "Icono en la lista de servidores", "Un PNG de 64×64."),
            texto(
                "favicon_path",
                "Archivo del icono",
                "Dentro de la carpeta del servidor, por ejemplo icon.png. Vacío: el del motor.",
            )
            .opcional(),
            texto("status_contact_details", "Contacto", "Cómo dar contigo; sale junto al servidor. Vacío: nada.")
                .avanzada(),
        ],
    },
    Seccion {
        id: "mundo",
        nombre: "Mundo",
        ayuda: "Qué mundo se abre y cómo se guarda.",
        opciones: &[
            opcion_de(
                "default_level_name",
                "Carpeta del mundo",
                Tipo::Carpeta,
                "Cámbiala para abrir otro mundo; el de antes se queda guardado.",
            ),
            texto("seed", "Semilla", "Solo cuenta al crear un mundo; uno ya hecho conserva la suya."),
            si("allow_nether", "Nether", ""),
            si("allow_end", "End", ""),
            opcion_de(
                "world.chunk.type",
                "Formato del mundo",
                Tipo::Eleccion(&[
                    ("pump", "Pump (el más rápido)"),
                    ("linear", "Linear (ocupa menos)"),
                    ("anvil", "Anvil (el de Minecraft)"),
                ]),
                "Anvil es el que entienden Minecraft y los demás servidores. Si lo cambias, el mundo se convierte entero \
                 la próxima vez que se encienda: haz antes una copia.",
            ),
            opcion_de(
                "world.chunk.compression.algorithm",
                "Compresión de Anvil",
                Tipo::Eleccion(&[("LZ4", "LZ4 (rápida)"), ("ZLib", "ZLib (la de Minecraft)"), ("GZip", "GZip")]),
                "Solo con el formato Anvil.",
            )
            .opcional()
            .avanzada(),
            entero("world.chunk.compression.level", "Nivel de compresión de Anvil", 0, 9, "", "Solo con ZLib o GZip.")
                .opcional()
                .avanzada(),
            opcion_de(
                "world.lighting",
                "Luz",
                Tipo::Eleccion(&[("default", "Normal"), ("full", "Todo iluminado"), ("dark", "Todo a oscuras")]),
                "«Todo iluminado» no calcula sombras: ahorra trabajo en mundos de construir.",
            )
            .avanzada(),
            entero(
                "world.autosave_ticks",
                "Guardar el mundo cada",
                0,
                1_728_000,
                "ticks",
                "20 ticks son un segundo. Con 0 solo se guarda al apagar o con save-all.",
            ),
            si("player_data.save_player_data", "Guardar a los jugadores", "Inventario, sitio, vida y experiencia."),
            entero(
                "player_data.save_player_cron_interval",
                "Guardar a los jugadores cada",
                1,
                86_400,
                "s",
                "Además de al salir.",
            ),
            si("advancement.enabled", "Progresos", "Apagado, nadie consigue progresos."),
            si("advancement.save_advancements", "Guardar los progresos", "").avanzada(),
            si("recipe.send_recipes", "Libro de recetas", "").avanzada(),
            lista(
                "initial_enabled_packs",
                "Paquetes de datos de un mundo nuevo",
                "minecart_improvements, redstone_experiments o trade_rebalance hacen un mundo experimental.",
            )
            .avanzada(),
            lista("initial_disabled_packs", "Paquetes de datos apagados", "En un mundo nuevo.").avanzada(),
            si("fun.april_fools", "Bromas del 1 de abril", "").avanzada(),
        ],
    },
    Seccion {
        id: "rendimiento",
        nombre: "Rendimiento",
        ayuda: "Lo que más pesa es la distancia. Los hilos y la prioridad están en «Este PC».",
        opciones: &[
            entero(
                "networking.java.view_distance",
                "Distancia de visión",
                2,
                64,
                "chunks",
                "Hasta dónde se ve. Es lo que más memoria y red gasta: doblarla cuesta cuatro veces más.",
            ),
            entero(
                "networking.java.simulation_distance",
                "Distancia de simulación",
                1,
                64,
                "chunks",
                "Hasta dónde se mueven criaturas, cultivos y redstone. Es lo que más procesador gasta.",
            ),
            decimal(
                "tps",
                "Velocidad del juego",
                1.0,
                1000.0,
                "TPS",
                "Minecraft va a 20. Más alto acelera todo el juego y gasta más.",
            )
            .avanzada(),
            si(
                "networking.java.compression.enabled",
                "Comprimir la red",
                "Apagado gasta menos procesador y mucha más red: solo si juegan todos en casa.",
            ),
            entero(
                "networking.java.compression.threshold",
                "Comprimir a partir de",
                0,
                2_097_151,
                "bytes",
                "Los paquetes más pequeños van tal cual.",
            )
            .avanzada(),
            entero(
                "networking.java.compression.level",
                "Nivel de compresión",
                0,
                9,
                "",
                "1 es el más rápido; 9, el que menos red gasta.",
            ),
            entero(
                "world.chunk_io_threads",
                "Hilos del disco",
                0,
                256,
                "",
                "Con 0 se eligen solos. Súbelo solo si el mundo está en un disco de red.",
            )
            .avanzada(),
            decimal(
                "world.entity_islands.unaudited_reach",
                "Separación entre grupos de criaturas",
                0.0,
                256.0,
                "bloques",
                "Los grupos separados se calculan a la vez. Más baja reparte más trabajo, pero puede desordenarlo.",
            )
            .avanzada(),
            decimal(
                "world.entity_islands.knockback_reach",
                "Empuje entre grupos de criaturas",
                0.0,
                256.0,
                "bloques",
                "Súbelo si hay cañones de TNT.",
            )
            .avanzada(),
        ],
    },
    Seccion {
        id: "java",
        nombre: "Java",
        ayuda: "Cómo entran los jugadores de Minecraft Java.",
        opciones: &[
            si("networking.java.enabled", "Dejar entrar desde Java", ""),
            opcion_de(
                "networking.java.address",
                "Dirección",
                Tipo::Direccion,
                "0.0.0.0 escucha en todas las redes; 127.0.0.1, solo en este PC. El puerto normal es 25565.",
            ),
            si("networking.java.encryption", "Cifrado", "Hace falta para «Solo cuentas de Minecraft»."),
            entero("networking.java.keep_alive_time", "Comprobar que siguen ahí cada", 1, 600, "s", "").avanzada(),
            si(
                "networking.java.packet_limiter.enabled",
                "Frenar a quien manda demasiados paquetes",
                "Echa a quien intenta tumbar el servidor.",
            ),
            decimal(
                "networking.java.packet_limiter.max_packet_rate",
                "Paquetes por segundo",
                0.0,
                100_000.0,
                "",
                "Por jugador. Con 0 no hay tope.",
            )
            .avanzada(),
            decimal(
                "networking.java.packet_limiter.burst_capacity",
                "Paquetes de golpe",
                0.0,
                100_000.0,
                "",
                "Cuántos se dejan pasar seguidos.",
            )
            .avanzada(),
            texto("networking.java.packet_limiter.kick_message", "Mensaje al echar por paquetes", "").avanzada(),
            si(
                "networking.java.book_size.enabled",
                "Limitar los libros",
                "Un cofre de libros enormes puede echar a todo el que se acerque.",
            )
            .avanzada(),
            entero("networking.java.book_size.page_max", "Tamaño de una página", 1, 65_535, "bytes", "").avanzada(),
            decimal("networking.java.book_size.total_multiplier", "Tamaño del libro entero", 0.3, 1.0, "", "")
                .avanzada(),
        ],
    },
    Seccion {
        id: "cuentas",
        nombre: "Cuentas y aspectos",
        ayuda: "Con quién se comprueban las cuentas y qué aspectos se ven. Lo normal es no tocarlo.",
        opciones: &[
            si("networking.java.authentication.enabled", "Preguntar a Mojang", "").avanzada(),
            texto("networking.java.authentication.url", "Otro servidor de cuentas", "Vacío: el de Mojang.")
                .opcional()
                .avanzada(),
            lista(
                "networking.java.authentication.fallbacks",
                "Servidores de cuentas de reserva",
                "Por si el primero no contesta.",
            )
            .avanzada(),
            texto(
                "networking.java.authentication.profile_by_name_url",
                "Buscar perfiles por nombre en",
                "Con {username} donde va el nombre.",
            )
            .opcional()
            .avanzada(),
            lista("networking.java.authentication.profile_by_name_fallbacks", "Reservas para buscar por nombre", "")
                .avanzada(),
            texto(
                "networking.java.authentication.profile_by_uuid_url",
                "Buscar perfiles por UUID en",
                "Con {uuid} donde va el UUID.",
            )
            .opcional()
            .avanzada(),
            lista("networking.java.authentication.profile_by_uuid_fallbacks", "Reservas para buscar por UUID", "")
                .avanzada(),
            texto("networking.java.authentication.services_url", "Servicios públicos", "Lo usan Mojang y Drasl.")
                .opcional()
                .avanzada(),
            entero("networking.java.authentication.connect_timeout", "Espera al conectar", 100, 120_000, "ms", "")
                .avanzada(),
            entero("networking.java.authentication.read_timeout", "Espera de la respuesta", 100, 120_000, "ms", "")
                .avanzada(),
            si(
                "networking.java.authentication.prevent_proxy_connections",
                "No dejar entrar por VPN o proxy",
                "La IP del jugador tiene que ser la misma con la que inició sesión.",
            ),
            texto(
                "networking.java.authentication.prevent_proxy_connection_auth_url",
                "Servidor para comprobar la IP",
                "Vacío: el de Mojang.",
            )
            .opcional()
            .avanzada(),
            si(
                "networking.java.authentication.player_profile.allow_banned_players",
                "Dejar entrar a cuentas sancionadas por Mojang",
                "",
            )
            .avanzada(),
            lista(
                "networking.java.authentication.player_profile.allowed_actions",
                "Sanciones que se dejan pasar",
                "FORCED_NAME_CHANGE y USING_BANNED_SKIN.",
            )
            .avanzada(),
            si("networking.java.authentication.textures.enabled", "Aspectos de los jugadores", ""),
            si("networking.java.authentication.textures.types.skin", "Skins", ""),
            si("networking.java.authentication.textures.types.cape", "Capas", ""),
            si("networking.java.authentication.textures.types.elytra", "Élitros", ""),
            lista("networking.java.authentication.textures.allowed_url_schemes", "Protocolos de los aspectos", "")
                .avanzada(),
            lista(
                "networking.java.authentication.textures.allowed_url_domains",
                "Webs de los aspectos",
                "De dónde se pueden bajar.",
            )
            .avanzada(),
        ],
    },
    Seccion {
        id: "bedrock",
        nombre: "Bedrock",
        ayuda: "Móvil, consolas y Minecraft para Windows, en el mismo mundo que Java.",
        opciones: &[
            si("networking.bedrock.enabled", "Dejar entrar desde Bedrock", ""),
            opcion_de(
                "networking.bedrock.motd",
                "Descripción",
                Tipo::Parrafo,
                "Lo que sale en la lista de servidores.",
            ),
            entero("networking.bedrock.max_players", "Jugadores a la vez", 0, 100_000, "", "Con 0 no hay tope."),
            si("networking.bedrock.online_mode", "Solo cuentas de Xbox", ""),
            texto(
                "networking.bedrock.username_prefix",
                "Prefijo de los nombres",
                "Un punto, por ejemplo, para que nadie de Bedrock se llame como alguien de Java.",
            ),
            si(
                "networking.bedrock.replace_username_spaces",
                "Cambiar los espacios de los nombres por _",
                "Con espacios no se pueden usar en los comandos.",
            )
            .avanzada(),
            entero("networking.bedrock.view_distance", "Distancia de visión", 2, 64, "chunks", ""),
            entero("networking.bedrock.simulation_distance", "Distancia de simulación", 1, 64, "chunks", ""),
            si("networking.bedrock.chunk_caching", "Caché de chunks", "El móvil no vuelve a bajar lo que ya tiene.")
                .avanzada(),
            si("networking.bedrock.compression.enabled", "Comprimir la red", "").avanzada(),
            entero("networking.bedrock.compression.threshold", "Comprimir a partir de", 0, 65_535, "bytes", "")
                .avanzada(),
            entero("networking.bedrock.compression.level", "Nivel de compresión", 0, 9, "", "").avanzada(),
            si("networking.bedrock.authentication.enabled", "Preguntar a Xbox Live", "").avanzada(),
            texto("networking.bedrock.authentication.url", "Otro servidor de cuentas", "Vacío: el de Microsoft.")
                .opcional()
                .avanzada(),
            entero("networking.bedrock.authentication.connect_timeout", "Espera al conectar", 100, 120_000, "ms", "")
                .avanzada(),
            entero("networking.bedrock.authentication.read_timeout", "Espera de la respuesta", 100, 120_000, "ms", "")
                .avanzada(),
            si("networking.bedrock.nethernet.enabled", "NetherNet", "La forma de conectar de Bedrock.").avanzada(),
            opcion_de(
                "networking.bedrock.nethernet.address",
                "Dirección",
                Tipo::Direccion,
                "El puerto normal es 19132, en TCP y UDP.",
            ),
            opcion_de(
                "networking.bedrock.nethernet.external_ip",
                "IP pública",
                Tipo::Ip,
                "La de tu conexión, si el PC está detrás de un router y entra gente de fuera.",
            )
            .opcional()
            .avanzada(),
            texto(
                "networking.bedrock.nethernet.identity_key",
                "Archivo de identidad",
                "Si se pierde, los de Bedrock tendrán que volver a aceptar el servidor.",
            )
            .avanzada(),
            lista("networking.bedrock.nethernet.stun_servers", "Servidores STUN", "").avanzada(),
            si("networking.bedrock.packet_limiter.enabled", "Frenar a quien manda demasiados paquetes", "").avanzada(),
            decimal(
                "networking.bedrock.packet_limiter.max_packet_rate",
                "Paquetes por segundo",
                0.0,
                100_000.0,
                "",
                "Por jugador. Con 0 no hay tope.",
            )
            .avanzada(),
            decimal("networking.bedrock.packet_limiter.burst_capacity", "Paquetes de golpe", 0.0, 100_000.0, "", "")
                .avanzada(),
            texto("networking.bedrock.packet_limiter.kick_message", "Mensaje al echar por paquetes", "").avanzada(),
        ],
    },
    Seccion {
        id: "chat",
        nombre: "Chat",
        ayuda: "",
        opciones: &[
            texto("chat.format", "Cómo sale un mensaje", "{DISPLAYNAME} es quien habla y {MESSAGE}, lo que dice."),
            si("chat.anti_spam.enabled", "Parar el spam", "Echa a quien escribe demasiado seguido."),
            si("chat.anti_spam.ops_bypass", "Los operadores escriben sin límite", ""),
            entero(
                "chat.anti_spam.message_cost",
                "Lo que cuesta cada mensaje",
                0,
                100_000,
                "ticks",
                "Cada mensaje suma esto; al pasar el límite, fuera.",
            )
            .avanzada(),
            entero("chat.anti_spam.decay_per_tick", "Lo que se perdona cada tick", 0, 100_000, "", "").avanzada(),
            entero("chat.anti_spam.spam_threshold", "Límite", 0, 1_000_000, "ticks", "").avanzada(),
            entero(
                "chat.anti_spam.chat_spam_threshold_seconds",
                "Límite del chat",
                0,
                86_400,
                "s",
                "Vacío: el límite de arriba.",
            )
            .opcional()
            .avanzada(),
            entero(
                "chat.anti_spam.command_spam_threshold_seconds",
                "Límite de los comandos",
                0,
                86_400,
                "s",
                "Vacío: el límite de arriba.",
            )
            .opcional()
            .avanzada(),
            si(
                "allow_chat_reports",
                "Chat firmado",
                "Los mensajes se pueden denunciar a Mojang. Necesita «Solo cuentas de Minecraft».",
            )
            .avanzada(),
        ],
    },
    Seccion {
        id: "combate",
        nombre: "Combate",
        ayuda: "",
        opciones: &[
            si("pvp.enabled", "Los jugadores se pueden pegar", ""),
            si("pvp.knockback", "Empuje de los golpes", ""),
            si("pvp.protect_creative", "No se puede pegar a quien está en creativo", ""),
            si("pvp.hurt_animation", "Temblor al recibir un golpe", "").avanzada(),
            si("pvp.swing", "Mover el brazo al pegar", "").avanzada(),
        ],
    },
    Seccion {
        id: "comandos",
        nombre: "Comandos y permisos",
        ayuda: "",
        opciones: &[
            opcion_de("op_permission_level", "Lo que da /op", NIVELES, ""),
            opcion_de(
                "commands.default_op_level",
                "Lo que puede quien no es operador",
                NIVELES,
                "Déjalo en «Todos» salvo entre amigos: más alto da comandos a cualquiera.",
            ),
            si("commands.log_console", "Ver en la consola los comandos de los jugadores", ""),
            si("commands.broadcast_console_to_ops", "Avisar a los operadores de lo que se hace desde la consola", ""),
        ],
    },
    Seccion {
        id: "plugins",
        nombre: "Plugins",
        ayuda: "Los de Pumpkin (.wasm). Los de Bukkit o Fabric no sirven.",
        opciones: &[
            si("plugins.enabled", "Cargar plugins", ""),
            si("plugins.hot_reload", "Recargar al cambiar un plugin", "Sin apagar el servidor.").avanzada(),
            si("plugins.allow_unsigned", "Dejar plugins sin firma", "Casi ninguno la lleva todavía."),
            si("plugins.verify_signatures", "Comprobar las firmas", "").avanzada(),
            si(
                "plugins.ask_permission_confirmation",
                "No dar permisos sin permiso tuyo",
                "Un plugin que pida permisos no se carga hasta que se los des abajo. Apagado, se le dan todos.",
            ),
            lista("plugins.allowed_permissions", "Permisos para todos", "Los que cualquier plugin puede usar.")
                .avanzada(),
            lista("plugins.blocked_permissions", "Permisos para ninguno", "").avanzada(),
            si("plugins.inherit_env", "Ver las variables de entorno de este PC", "").avanzada(),
            si("plugins.loopback_only", "Solo red de este PC", "Ningún plugin sale a internet.").avanzada(),
            entero("plugins.max_memory_mb", "Memoria máxima de cada uno", 1, 1 << 20, "MB", "Vacío: sin tope.")
                .opcional()
                .avanzada(),
        ],
    },
    Seccion {
        id: "recursos",
        nombre: "Paquete de recursos",
        ayuda: "Las texturas y sonidos que el servidor ofrece al entrar.",
        opciones: &[
            si("resource_pack.java.enabled", "Ofrecer un paquete", ""),
            texto("resource_pack.java.url", "Enlace de descarga", "Directo al .zip."),
            texto(
                "resource_pack.java.sha1",
                "SHA-1 del .zip",
                "40 letras y números. Así el jugador no lo vuelve a bajar si no cambia.",
            ),
            texto("resource_pack.java.prompt_message", "Mensaje al ofrecerlo", ""),
            si("resource_pack.java.force", "Obligatorio", "Quien no lo acepte no entra."),
            si("resource_pack.bedrock.enabled", "Ofrecer paquetes en Bedrock", "").avanzada(),
            si("resource_pack.bedrock.force", "Obligatorios en Bedrock", "").avanzada(),
        ],
    },
    Seccion {
        id: "enlaces",
        nombre: "Enlaces",
        ayuda: "Los que salen en el menú de pausa. Vacío: no sale.",
        opciones: &[
            si("server_links.enabled", "Enseñar los enlaces", ""),
            texto("server_links.website", "Web", ""),
            texto("server_links.community", "Comunidad", ""),
            texto("server_links.support", "Ayuda", ""),
            texto("server_links.bug_report", "Avisar de un fallo", ""),
            texto("server_links.feedback", "Opiniones", ""),
            texto("server_links.status", "Estado", ""),
            texto("server_links.forums", "Foro", ""),
            texto("server_links.news", "Noticias", ""),
            texto("server_links.announcements", "Anuncios", ""),
        ],
    },
    Seccion {
        id: "red",
        nombre: "Red y proxies",
        ayuda: "Para que el servidor se vea en casa, y para ponerlo detrás de un proxy.",
        opciones: &[
            si(
                "networking.lan_broadcast.enabled",
                "Verse en la red de casa",
                "Sale solo en Multijugador a quien esté en la misma red.",
            ),
            texto("networking.lan_broadcast.motd", "Descripción en la red de casa", "Vacía: la misma de siempre.")
                .opcional()
                .avanzada(),
            entero("networking.lan_broadcast.port", "Puerto del aviso", 1, 65_535, "", "Vacío: uno cualquiera.")
                .opcional()
                .avanzada(),
            si(
                "accepts_transfers",
                "Recibir jugadores de otros servidores",
                "Con el comando transfer del otro servidor.",
            ),
            si("networking.query.enabled", "Query", "Para webs y bots que enseñan quién está dentro.").avanzada(),
            opcion_de("networking.query.address", "Dirección de Query", Tipo::Direccion, "").avanzada(),
            si("networking.proxy.enabled", "Está detrás de un proxy", "").avanzada(),
            si("networking.proxy.velocity.enabled", "Velocity", "").avanzada(),
            opcion_de(
                "networking.proxy.velocity.secret",
                "Secreto de Velocity",
                Tipo::Secreto,
                "Lo que hay en forwarding.secret.",
            )
            .avanzada(),
            si("networking.proxy.bungeecord.enabled", "BungeeCord", "").avanzada(),
            opcion_de(
                "networking.proxy.bungeecord.secret",
                "Secreto de BungeeGuard",
                Tipo::Secreto,
                "Sin él, cualquiera que llegue al puerto puede hacerse pasar por otro.",
            )
            .avanzada(),
            si("networking.proxy.haproxy.enabled", "HAProxy", "Protocolo PROXY v1 y v2.").avanzada(),
            si("networking.proxy.vine.enabled", "Vine", "").avanzada(),
            texto("networking.proxy.vine.public_key", "Clave pública de Vine", "64 letras y números.").avanzada(),
            opcion_de(
                "networking.proxy.vine.secret",
                "Secreto de Vine",
                Tipo::Secreto,
                "Solo si no pones la clave pública.",
            )
            .avanzada(),
            si(
                "networking.management.enabled",
                "Protocolo de administración",
                "El de Minecraft (MSMP), para programas de fuera. Majestic Host no lo necesita.",
            )
            .avanzada(),
            opcion_de("networking.management.address", "Dirección de administración", Tipo::Direccion, "").avanzada(),
            opcion_de(
                "networking.management.secret",
                "Clave de administración",
                Tipo::Secreto,
                "40 letras y números. Vacía: se inventa una al abrir.",
            )
            .avanzada(),
            lista("networking.management.allowed_origins", "Webs que pueden administrar", "").avanzada(),
            entero(
                "networking.management.status_heartbeat_interval",
                "Mandar el estado cada",
                0,
                86_400,
                "s",
                "Con 0 no se manda.",
            )
            .avanzada(),
        ],
    },
    Seccion {
        id: "registro",
        nombre: "Registro",
        ayuda: "Lo que sale en la consola y se guarda en la carpeta logs.",
        opciones: &[
            opcion_de(
                "logging.level",
                "Cuánto contar",
                Tipo::Eleccion(&[
                    ("info", "Lo normal"),
                    ("warn", "Solo avisos y errores"),
                    ("error", "Solo errores"),
                    ("debug", "Con detalle"),
                    ("trace", "Todo (va más lento)"),
                    ("off", "Nada"),
                ]),
                "",
            ),
            si("scrub_ips", "Tapar las IP de los jugadores", "Para poder enseñar el registro sin problemas."),
            texto("logging.file", "Archivo", "Dentro de logs. Vacío: no se guarda.").avanzada(),
            si("logging.timestamp", "Poner la hora", "").avanzada(),
            texto("logging.timestamp_format", "Formato de la hora", "").avanzada(),
            si("logging.threads", "Poner el nombre del hilo", "").avanzada(),
            si("logging.thread_ids", "Poner el número del hilo", "").avanzada(),
            si("logging.target", "Poner la parte del motor que habla", "").avanzada(),
        ],
    },
    Seccion {
        id: "estadisticas",
        nombre: "Estadísticas de Pumpkin",
        ayuda: "Datos de uso para los autores del motor. Majestic Host las deja apagadas.",
        opciones: &[
            si(
                "telemetry.enabled",
                "Mandar estadísticas",
                "Cuántos juegan, con qué cliente, en qué idioma y cuánto rato, sin sus nombres.",
            )
            .avanzada(),
            texto("telemetry.endpoint", "A dónde", "").avanzada(),
            entero("telemetry.interval_secs", "Cada cuánto", 60, 86_400, "s", "").avanzada(),
            si("telemetry.public", "Salir en su lista pública", "").avanzada(),
            texto("telemetry.server_name", "Nombre en la lista", "").opcional().avanzada(),
        ],
    },
];
