# Majestic Host

Monta y lleva tu propio servidor de Minecraft en tu PC, sin pagar un hosting. Con motor propio, **Majestic Core**, escrito
entero en Rust para que el servidor y el juego quepan en la misma máquina.

**[Descargar MajesticHost.exe](https://github.com/drazydaniel2002-bit/host/releases/download/majestic-host/MajesticHost.exe)** (Windows de 64 bits, siempre la última)

Ábrelo, pulsa **Crear un servidor** y ya está: la primera vez baja el motor y después enciende en menos de un segundo.

## Majestic Core frente a Paper y Purpur

| | Majestic Core | Paper | Purpur | |
|---|---|---|---|---|
| De apagado a jugando, en un mundo nuevo | **6 s** | 35 s | 35 s | 5,7 veces antes |
| Memoria, encendido y sin nadie | **90 MB** | 888 MB | 963 MB | 10 veces menos |
| Memoria, seis jugadores explorando | **247 MB** | 1.226 MB | 1.325 MB | 5 veces menos |
| Procesador por cada chunk explorado | **3,1 ms** | 14,1 ms | 11,5 ms | 4 veces menos |
| Procesador, 600 criaturas y seis jugadores | **0,27 núcleos** | 0,49 | 0,50 | un 45 % menos |

Y con seis jugadores de **Bedrock** entre 600 criaturas:

| | Majestic Core | Paper con Geyser | |
|---|---|---|---|
| Procesador | **0,39 núcleos** | 1,01 núcleos | un 60 % menos |
| Memoria | **247 MB** | 1.964 MB | 8 veces menos |

Cómo se ha medido, y dónde no hay ventaja, en [majestic/docs/MOTOR.md](majestic/docs/MOTOR.md#frente-a-paper-y-purpur).

## Lo que hace

- **Recomendado para tu PC**: mira tu procesador y tu memoria y propone la configuración. También hay otras ya hechas y el
  modo a mano, con cada opción por separado.
- **Java, y Bedrock si quieres**: un interruptor. El puente de Bedrock va dentro del motor; apagado no gasta nada.
- **Plugins**: los nuestros en Rust y WebAssembly, encerrados con los permisos que les des. Y con un puente opcional, los
  `.jar` de Paper, como LuckPerms o EssentialsX.
- **Consola** en vivo con historial y autocompletado, archivos, configuración entera explicada en español, copias, tareas a
  su hora, jugadores, y el puerto del router.
- **Sigue encendido aunque cierres la ventana.** Si se cae, vuelve solo; si se cuelga, lo reinicia.

También se maneja sin ventana, con `majestic-host-cli`.

## Lo que todavía no

- Mods de servidor de Forge, Fabric o NeoForge.
- Los plugins de Paper que se meten en las tripas del servidor de Mojang.
- Versiones de Minecraft que no sean la 26.4.

## Por dentro

| Pieza | Dónde | Licencia |
|---|---|---|
| Majestic Core, el motor | la raíz | GPL-3.0 |
| Núcleo: servidores, guardián, configuración, copias, red | [`majestic/nucleo`](majestic/nucleo) | LGPL-3.0 |
| Panel: `MajesticHost.exe` | [`majestic/panel`](majestic/panel) | LGPL-3.0 |

- [Cómo está hecho y cómo se trabaja en él](majestic/LEEME.md)
- [Lo que cambia en el motor y lo que se ha medido](majestic/docs/MOTOR.md)
- [Cómo meterlo en Majestic Launcher](majestic/docs/INTEGRACION.md)
- [Créditos y licencias](AVISOS.md)

NOT AN OFFICIAL MINECRAFT PRODUCT. NOT APPROVED BY OR ASSOCIATED WITH MOJANG OR MICROSOFT.
