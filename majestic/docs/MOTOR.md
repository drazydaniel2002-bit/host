# El motor: qué cambia respecto a Pumpkin y cuánto se nota

El motor es Pumpkin con lo mínimo encima. La regla: **el juego se comporta igual que en Pumpkin**. Se toca cómo se hace el
trabajo, nunca lo que pasa en el mundo. Y no se queda nada que no se haya medido.

## Lo que es nuestro

| Archivo | Qué hace |
|---|---|
| `crates/pumpkin-world/src/poi/mod.rs` | `sections_to_village` mira solo las secciones que tienen algún punto de interés |
| `crates/pumpkin-world/src/chunk_system/` (`chunk_state.rs`, `chunk_loading.rs`, `schedule.rs`, `generation.rs`) | los anillos: qué se genera alrededor de un chunk y qué se guarda a medias |
| `crates/pumpkin-util/src/noise/perlin.rs` | el ruido por volúmenes enteros en vez de punto a punto |
| `crates/pumpkin-world/src/generation/surface/program.rs`, `surface/mod.rs` y `proto_chunk.rs` | las reglas de la superficie podadas por chunk, y el relleno |
| `crates/pumpkin-world/src/generation/noise/aquifer_sampler.rs` | el agua y la lava bajo tierra |
| `crates/pumpkin-world/examples/stages.rs` | la medida por etapas, con la huella del mundo |
| `crates/pumpkin-util/src/threads.rs` y quien lo usa (`pumpkin-core/src/server/mod.rs`, `pumpkin-world/src/chunk/io/pool.rs`, `pumpkin-world/src/chunk_system/schedule.rs`, `pumpkin/src/main.rs`) | cuántos hilos abre: `MAJESTIC_HILOS` y `MAJESTIC_HILOS_TERRENO`. Sin ellas, los de Pumpkin |
| `crates/pumpkin/src/majestic.rs` y tres líneas de `dedicated_server.rs` | el puente con el guardián, solo con `MAJESTIC_GUARDIAN=1` |
| `crates/pumpkin/src/main.rs` | en Windows, el temporizador de 1 ms; y el asignador `mimalloc`, detrás de una opción de Cargo |
| `tools/majestic-banco` | el banco de pruebas |

Para verlo: `git diff <último commit de Pumpkin> -- crates tools Cargo.toml`.

## Las aldeas: el fallo de rendimiento que había

Muchas criaturas preguntan varias veces por tick a qué distancia están de una aldea. Pumpkin lo contestaba buscando, una a
una, las 377 secciones que hay a 6 o menos de distancia, y casi siempre estaban todas vacías. Con 600 criaturas en el
mismo sitio, eso era **el 90 % del tiempo del servidor**.

Ahora se recorren solo las secciones con algún punto de interés de las regiones de alrededor, que suelen ser unas pocas. La
prueba `sections_to_village_matches_checking_every_section` compara la respuesta con la de mirarlas todas.

## El terreno: el mismo mundo con menos trabajo

Generar terreno es lo que más procesador pide, y en un PC flojo es lo que se nota al volar. Todo lo de aquí da **el mismo
mundo, bloque a bloque**; quien toque algo lo tiene que demostrar igual (abajo).

- **Los anillos.** Para acabar un chunk hacen falta los de alrededor a medio hacer. Pumpkin pedía un anillo de más: el
  último paso esperaba a los ocho vecinos sin usarlos, y el anillo de fuera ponía terreno cuando solo se miran sus biomas.
  Ahora son cuatro: luz, decoración, cuevas y biomas. Con vista 10, por jugador, 729 chunks con terreno en vez de 961.
- **El ruido.** Cada volumen se calculaba punto a punto. Lo que solo depende de la altura se calcula ahora una vez y vale
  para todas las columnas, y lo que solo depende de la columna, una vez para todas sus alturas. Con las instrucciones que
  tiene cualquier PC de 64 bits.
- **La superficie.** Un árbol de más de 350 reglas se recorría por cada bloque. Ahora se poda una vez por chunk: se quitan
  las de biomas que no están y se parte por alturas; en casi toda la piedra no queda ninguna.
- **El agua subterránea.** Los doce puntos que se miran por bloque son los mismos en toda la celda de la columna.
- **El relleno.** Bajo el primer bloque sólido de una columna no hay mapas de altura que tocar: solo se escribe el bloque.
- **El disco.** Los chunks del borde que solo tienen biomas no se guardan: sacarlos otra vez de la semilla cuesta menos que
  escribirlos.

Cómo se demuestra que el mundo es el mismo:

```bash
cargo run --release -p pumpkin-world --example stages -- 8
```

Da los milisegundos de cada etapa y una huella de todos los bloques y de la luz de cada dimensión. Con el código de antes y
con el de ahora las huellas tienen que ser iguales. Además, `cargo test -p pumpkin-world` compara cada etapa con lo que
genera el Minecraft original y, bloque a bloque, las reglas podadas con las enteras.

## Repartir el PC

Pumpkin abre cada grupo de hilos (la red, el juego, el terreno, el disco) con tantos como procesadores hay. En un PC que
solo aloja está bien; en el que además se juega, el servidor le quita los núcleos al juego cada vez que alguien explora.

| Modo | Hilos del servidor | De ellos, para terreno nuevo | Prioridad |
|---|---|---|---|
| Todo para el servidor | todos | tres de cada cuatro | alta |
| Compartido con el juego | la mitad | la mitad de esos | normal |
| De fondo | 2 | 1 | baja |

Está en `majestic/nucleo/src/equipo.rs` (`reparto`), y todo se puede poner a mano en la página Rendimiento.

## El reloj de Windows

Un tick dura 50 ms, y entre uno y otro el motor duerme. El reloj normal de Windows va a saltos de 15,6 ms, así que
despertaría tarde y a destiempo. El motor pide el de 1 ms mientras está abierto.

## Medir

```bash
cargo build --release -p pumpkin && cargo build --release -p majestic-banco
target/release/majestic-banco --motor target/release/pumpkin
tools/majestic-banco/comparar.py target/release/majestic-banco antes=<motor> ahora=<motor>
```

El banco abre el motor en una carpeta nueva, siempre con la misma semilla, y le conecta jugadores de mentira:

- `arranque`: cuánto tarda en encender y cuánto ocupa sin nadie.
- `terreno`: un jugador quieto con vista 20 en un mundo nuevo: cuánto se tarda en generarlo entero. Siempre el mismo
  trabajo, así que es la que compara motores.
- `explorar`: 6 jugadores volando en direcciones distintas por terreno que no existe. Lo que cuesta depende de lo que
  recorran: vale para ver cómo va, no para comparar en máquinas que no llegan.
- `criaturas`: 600 criaturas juntas con los jugadores al lado.

El workflow `medir` hace la comparación completa en GitHub: compila Pumpkin sin tocar y cada variante nuestra con los mismos
ajustes y las alterna en la misma máquina, en dos máquinas a la vez.

<!-- medidas -->
