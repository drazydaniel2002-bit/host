# Majestic Host

Monta y lleva tu propio servidor de Minecraft (Java y Bedrock) en tu PC, sin pagar un hosting. Escrito entero en Rust.

**[Descargar MajesticHost.exe](https://github.com/drazydaniel2002-bit/host/releases/download/majestic-host/MajesticHost.exe)** (Windows de 64 bits, siempre la última)

Ábrelo, pulsa **Crear un servidor** y ya está: la primera vez baja el motor y después enciende en menos de un segundo.

## Lo que hace

- **Reparte el PC como tú digas**: todo para el servidor, compartido con el juego, o lo mínimo de fondo. Hilos,
  prioridad, distancias y el motor para AVX2 se ajustan solos a tu procesador, y se pueden cambiar a mano.
- **Todas las opciones del servidor**, explicadas en español, con buscador y sin dejarte guardar algo que no vale.
- **Sigue encendido aunque cierres la ventana.** Si se cae, vuelve solo; si se cuelga, lo reinicia.
- **Copias** del mundo con el servidor en marcha, solas o a mano, y volver a cualquiera de ellas.
- **Mundos** que ya tengas (de un jugador o de otro servidor), jugadores, administradores, lista blanca, plugins,
  tareas a su hora y el puerto del router.
- **Medidas en vivo**: tiempo por tick, procesador, memoria y jugadores.

También se maneja sin ventana, con `majestic-host-cli`.

## Cómo está hecho

| Pieza | Qué es | Dónde | Licencia |
|---|---|---|---|
| Motor | [Pumpkin](https://github.com/Pumpkin-MC/Pumpkin), el servidor de Minecraft en Rust, con cambios nuestros | la raíz del repo | GPL-3.0 |
| Núcleo | servidores, guardián, configuración, copias, red | [`majestic/nucleo`](../majestic/nucleo) | LGPL-3.0 |
| Panel | `MajesticHost.exe` | [`majestic/panel`](../majestic/panel) | LGPL-3.0 |

- [Cómo se trabaja en él y cómo se pone al día con Pumpkin](../majestic/LEEME.md)
- [Lo que cambia en el motor y lo que se ha medido](../majestic/docs/MOTOR.md)
- [Cómo meterlo en Majestic Launcher](../majestic/docs/INTEGRACION.md)

El mérito del servidor es del equipo de Pumpkin; [su README](../README.md) sigue en su sitio y aquí está
[su página de donaciones](https://pumpkinmc.org/donate/). Los fallos de Majestic Host se cuentan en este repositorio, no
en el suyo.

NOT AN OFFICIAL MINECRAFT PRODUCT. NOT APPROVED BY OR ASSOCIATED WITH MOJANG OR MICROSOFT.
