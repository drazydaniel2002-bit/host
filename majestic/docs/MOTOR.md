# Majestic Core: qué hemos cambiado y cuánto se nota

«La base» es el código del que partió el motor (`../../AVISOS.md`). La regla: **el juego se comporta igual que en ella**. Se
toca cómo se hace el trabajo, nunca lo que pasa en el mundo. Y no se queda nada que no se haya medido.

## Lo que es nuestro

| Archivo | Qué hace |
|---|---|
| `crates/pumpkin-world/src/poi/mod.rs` | `sections_to_village` mira solo las secciones que tienen algún punto de interés |
| `crates/pumpkin-world/src/chunk_system/` (`chunk_state.rs`, `chunk_loading.rs`, `schedule.rs`, `generation.rs`) | los anillos: qué se genera alrededor de un chunk |
| `crates/pumpkin-util/src/noise/perlin.rs` | el ruido por volúmenes enteros en vez de punto a punto |
| `crates/pumpkin-world/src/generation/surface/program.rs`, `surface/mod.rs` y `proto_chunk.rs` | las reglas de la superficie podadas por chunk, y el relleno |
| `crates/pumpkin-world/src/generation/noise/aquifer_sampler.rs` | el agua y la lava bajo tierra |
| `crates/pumpkin-world/examples/stages.rs` | la medida por etapas, con la huella del mundo |
| `crates/pumpkin-util/src/threads.rs` y quien lo usa (`pumpkin-core/src/server/mod.rs`, `pumpkin-world/src/chunk/io/pool.rs`, `pumpkin-world/src/chunk_system/schedule.rs`, `pumpkin/src/main.rs`) | cuántos hilos abre: `MAJESTIC_HILOS` y `MAJESTIC_HILOS_TERRENO`. Sin ellas, los de la base |
| `crates/pumpkin/src/majestic.rs` y tres líneas de `dedicated_server.rs` | el puente con el guardián, solo con `MAJESTIC_GUARDIAN=1` |
| `crates/pumpkin/src/main.rs` | en Windows, el temporizador de 1 ms |
| `crates/pumpkin-core/src/net/tick_hold.rs` y los dos `start_outgoing_packet_task` | los hilos de red se despiertan una vez por tick |
| `crates/pumpkin-core/src/world/spawner/natural_spawner.rs`, `world/environment/weather.rs` y `pumpkin-world/src/level.rs` | cada chunk activo se busca una vez por tick, y lo barato se mira antes que lo caro al hacer aparecer criaturas |
| `crates/pumpkin-core/src/net/bedrock/` (`mod.rs`, `blob_cache.rs`, `level_chunk.rs`, `nethernet/`), `pumpkin-protocol/src/bedrock/packet_{encoder,decoder}.rs` y `pumpkin-world/src/chunk/palette.rs` | el puente de Bedrock |
| `crates/pumpkin-config` y los textos que ve la gente | `core.toml`, Bedrock apagado mientras no se pida, y el nombre |
| `tools/majestic-banco` | el banco de pruebas |
| el apagado: `lib.rs`, `server/mod.rs` y `plugin/unload.rs` de `pumpkin-core` | las conexiones, los plugins y las tareas tienen un tiempo para terminar; pasado, se guarda el mundo sin ellos. Con varios plugins nativos, a veces uno no terminaba nunca y el guardián cerraba el motor a los 90 s sin guardar lo último |
| las criaturas de las estructuras: `spawn_entity` en `pumpkin-core/src/world/mod.rs` | generar mundo nunca espera a un plugin. Al nacer una aldea, el hilo que genera preguntaba a los plugins por cada aldeano y esperaba. Si otro plugin tenía el turno y esperaba ese mismo trozo, se quedaban todos parados para siempre: con Ultra RTP, WorldEdit y WorldGuard juntos pasaba en 9 de 9 pruebas de 9 s. Ahora la criatura entra en el mundo cuando contestan; si nadie escucha, igual que antes |

Para verlo: `git diff 731287dd6 -- crates tools Cargo.toml`.

## Las aldeas: el fallo de rendimiento que había

Muchas criaturas preguntan varias veces por tick a qué distancia están de una aldea. La base lo contestaba buscando, una a
una, las 377 secciones que hay a 6 o menos de distancia, y casi siempre estaban todas vacías. Con 600 criaturas en el
mismo sitio, eso era **el 90 % del tiempo del servidor**.

Ahora se recorren solo las secciones con algún punto de interés de las regiones de alrededor, que suelen ser unas pocas. La
prueba `sections_to_village_matches_checking_every_section` compara la respuesta con la de mirarlas todas.

## El terreno: el mismo mundo con menos trabajo

Generar terreno es lo que más procesador pide, y en un PC flojo es lo que se nota al volar. Todo lo de aquí da **el mismo
mundo, bloque a bloque**; quien toque algo lo tiene que demostrar igual (abajo).

- **Los anillos.** Para acabar un chunk hacen falta los de alrededor a medio hacer. La base pedía un anillo de más: el
  último paso esperaba a los ocho vecinos sin usarlos, y el anillo de fuera ponía terreno cuando solo se miran sus biomas.
  Ahora son cuatro: luz, decoración, cuevas y biomas. Con vista 10, por jugador, 729 chunks con terreno en vez de 961.
- **El ruido.** Cada volumen se calculaba punto a punto. Lo que solo depende de la altura se calcula ahora una vez y vale
  para todas las columnas, y lo que solo depende de la columna, una vez para todas sus alturas. Con las instrucciones que
  tiene cualquier PC de 64 bits.
- **La superficie.** Un árbol de más de 350 reglas se recorría por cada bloque. Ahora se poda una vez por chunk: se quitan
  las de biomas que no están y se parte por alturas; en casi toda la piedra no queda ninguna.
- **El agua subterránea.** Los doce puntos que se miran por bloque son los mismos en toda la celda de la columna.
- **El relleno.** Bajo el primer bloque sólido de una columna no hay mapas de altura que tocar: solo se escribe el bloque.

Cómo se demuestra que el mundo es el mismo:

```bash
cargo run --release -p pumpkin-world --example stages -- 8
```

Da los milisegundos de cada etapa y una huella de todos los bloques y de la luz de cada dimensión. Con el código de antes y
con el de ahora las huellas tienen que ser iguales. Además, `cargo test -p pumpkin-world` compara cada etapa con lo que
genera el Minecraft original y, bloque a bloque, las reglas podadas con las enteras.

## Los hilos: despertarlos también cuesta

Con 6 jugadores entre 600 criaturas, la cuarta parte del procesador no era juego: era dormir y despertar hilos.

- **La red.** El juego deja paquetes durante el tick y no sale nada hasta que acaba, como en el original. Pero cada paquete
  despertaba al hilo de ese jugador para encontrarse que aún no tocaba. Ahora espera al final del tick, que es cuando
  tiene trabajo (`TickHold`). Quien necesita que lo suyo salga ya, mete prisa.
- **El juego.** Cada tick se repartían entre todos los hilos diez tareas de unos microsegundos. Ahora lo pequeño se hace en
  el sitio y solo se reparte lo que compensa. Y si solo hay gente en un mundo, los otros dos no despiertan a nadie.

Juntas: un 35 % menos de procesador con criaturas y un tick un 14 % más corto.

## El puente de Bedrock

Va dentro del motor, en Rust, y habla con el juego por NetherNet (WebRTC), lo que usa Bedrock desde hace unas versiones. **Viene
apagado**: sin él no se abre ningún puerto ni hay ninguna tarea en marcha. Se enciende con `[networking.bedrock] enabled`.

No traduce los paquetes de Java: cada cosa que pasa en el mundo se escribe una vez para cada clase de jugador. Lo que se ha
hecho para que no se note:

- **Un envío por tick** en vez de uno por paquete: una compresión, un cifrado y un datagrama.
- **El terreno**, que se pasaba a su formato consultando una tabla por cada bloque, se pasa por secciones enteras.
- **Un solo puerto UDP** repartido por dirección, sin una tarea intermedia por jugador.
- **La memoria** de lo que se guarda por si el aparato lo pide otra vez tiene un tope de 512 KB por jugador.
- **Un fallo de la base**: si entraban varios a la vez, a alguno se le cortaba la conexión porque su primer paquete comprimido
  llegaba antes de que el servidor supiera que ya se comprimía. Se cambia el orden y ya no pasa.
- **Por si acaso, en Windows**: si un paquete caduca por el camino, Windows puede dar un error en el puerto entero, y la librería
  lo cerraría para todos. Se ignora y se sigue. Lo dice la documentación de Windows; aquí no se ha visto pasar.

Se prueba con un jugador de Bedrock de mentira que entra de verdad (`majestic-banco --bedrock`), en nuestro motor y en Geyser. La conexión se ha
comprobado además con la WebRTC de Chromium, que es la de referencia.

## Dónde se va el tiempo ahora

Con 6 jugadores entre 600 criaturas, el hilo del juego ya no tiene ningún punto que destaque:

| Qué | Parte del tick |
|---|---|
| Lo que miran las criaturas a su alrededor | 13,5 % |
| Leer bloques | 11,7 % |
| Decidir dónde aparecen criaturas | 10 % |
| Bloques que cambian solos: cultivos, hierba, hielo | 8 %, ya con el mínimo que pide el juego original |
| Lo demás | repartido, sin nada que destaque |

Lo siguiente que daría más, por orden:

1. **Repartir las criaturas por zonas entre varios hilos.** Es lo único que sube el techo de verdad, y lo más delicado: dos
   zonas vecinas se tocan (golpes, redstone, objetos). Solo se nota con cientos de criaturas o muchas bases a la vez.
2. **Que las criaturas lejanas miren menos a menudo.** Barato, pero cambia un poco cómo se portan: tendría que ser una opción.
3. **El cifrado y el transporte de Bedrock**: cuestan entre un 1,4 y un 2 % de un núcleo por jugador más que uno de Java.

## Repartir el PC

La base abre cada grupo de hilos (la red, el juego, el terreno, el disco) con tantos como procesadores hay. En un PC que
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
- `juntos`: como `explorar`, todos hacia el mismo lado: el terreno se genera una vez y se manda a cada uno.

Con `--bedrock` los jugadores entran por Bedrock. Con `--jar <servidor.jar> --java <java>` se mide un servidor de Java en vez
del nuestro, con el mismo mundo y los mismos jugadores, y con `--por <IP:puerto>` entran por lo que se le haya puesto delante.

El workflow `medir` hace la comparación completa en GitHub: compila la base sin tocar y cada variante nuestra con los mismos
ajustes y las alterna en la misma máquina, en dos máquinas a la vez.

## Frente a Paper y Purpur

Medido el 25 de diciembre de 2026 con el banco de aquí arriba: la misma máquina (Linux, 4 hilos, 16 GB), un servidor cada vez,
el mismo mundo y los mismos seis jugadores. Paper 26.4.1 (build 90) y Purpur 26.4.1 (build 2668) con Java 25, `-Xmx4G` y sus
ajustes de fábrica. El nuestro, compilado sin PGO ni LTO: el que se publica lleva las dos cosas.

| | Majestic Core | Paper | Purpur |
|---|---|---|---|
| Encender, hasta que admite jugadores | 0,03 s | 10,5 a 14 s | 13 a 14 s |
| Terreno nuevo: 841 chunks alrededor de uno | 6,0 s | 22,0 s | 20,8 s |
| Procesador para generarlos | 13,0 s | 53,2 s | 51,1 s |
| Memoria generando | 245 MB | 1258 MB | 1275 MB |
| Sin nadie: memoria | 90 MB | 888 MB | 963 MB |
| Sin nadie: núcleos | 0,011 | 0,078 | 0,084 |
| Seis explorando 25 s: chunks entregados | 6587 | 4760 | 5133 |
| Seis explorando: procesador por chunk | 3,1 ms | 14,1 ms | 11,5 ms |
| Seis explorando: memoria | 247 MB | 1226 MB | 1325 MB |
| Seis explorando: duración media del tick | 6,6 ms | 15,5 ms | 13,8 ms |
| 600 criaturas, 60 s: núcleos | 0,27 | 0,39 / 0,49 / 0,51 | 0,50 |
| 600 criaturas, 60 s: duración media del tick | 10,8 ms | 11,1 / 13,5 / 14,2 ms | 13,6 ms |

Con seis jugadores de Bedrock entre las 600 criaturas, 40 s, frente a Paper con Geyser 2.13.0 delante como programa aparte:

| | Majestic Core | Paper + Geyser |
|---|---|---|
| Núcleos | 0,39 | 0,68 + 0,33 = 1,01 |
| Memoria | 247 MB | 1270 + 694 = 1964 MB |
| Duración media del tick | 12,8 ms | 21,2 ms |
| Lo que cuesta tener Bedrock encendido sin nadie | 1,3 MB | 513 a 542 MB |

Lo que hay que saber para no engañarse:

- **Encender** no se compara tal cual: el nuestro no genera el terreno del principio hasta que entra alguien, y los otros
  adelantan una parte. Por eso en el panel se enseña la suma, encender y tener el terreno hecho.
- **Con criaturas la ventaja es la menor**, y en el tiempo de tick hay pasadas de Paper que quedan casi igual. A Java le
  sienta bien repetir lo mismo un rato; a los 20 s de encender la diferencia es mayor.
- **En la escena de explorar por Geyser** los jugadores apenas avanzaban, así que no se usa para comparar.
- **Con el puente de plugins de Paper puesto** hay un Java dentro: 1 GB más, y la ventaja de memoria desaparece.
- Paper hace más: lleva más de diez años puliendo casos raros y tiene muchísimos más plugins.

## Lo medido frente a la base

25 de diciembre de 2026, workflow `medir`, 4 vueltas por motor, máquinas de GitHub de 4 hilos (2 para terreno). La base es el
commit `731287dd6`, sin tocar y compilada con los mismos ajustes; la nuestra es la que se publica, la que ha aprendido
jugando. Donde hay dos números son dos máquinas distintas.

| Windows | La base | Majestic Core | |
|---|---|---|---|
| Terreno nuevo, chunks por segundo | 84 / 81 | 134 / 131 | +60 % |
| Procesador para generar lo mismo | 41,1 / 42,9 s | 25,6 / 26,8 s | −37 % |
| Memoria generando | 305 / 304 MB | 278 / 280 MB | −8 % |
| 600 criaturas: duración media del tick | 207 / 206 ms | 7,7 / 8,6 ms | −96 % |
| 600 criaturas: el 5 % peor de los ticks | 1106 / 1170 ms | 11,9 / 13,2 ms | −99 % |
| 6 jugadores volando: chunks entregados en 20 s | 3340 / 3168 | 5654 / 5471 | +70 % |
| 6 jugadores volando: duración media del tick | 9,5 / 10,5 ms | 15,2 / 17,1 ms | +62 % |
| Encendido y sin nadie: memoria | 37 / 36 MB | 36 / 36 MB | igual |

| Linux | La base | Majestic Core | |
|---|---|---|---|
| Terreno nuevo, chunks por segundo | 139 / 166 | 221 / 264 | +59 % |
| Procesador para generar lo mismo | 24,5 / 20,9 s | 15,5 / 13,4 s | −36 % |
| Memoria generando | 346 / 346 MB | 305 / 305 MB | −12 % |
| 600 criaturas: duración media del tick | 22,7 / 8,6 ms | 4,3 / 5,2 ms | −81 % / −39 % |
| 6 jugadores volando: duración media del tick | 12,1 / 15,7 ms | 11,7 / 12,8 ms | −4 % / −19 % |

El tick volando en Windows sube porque en el mismo tiempo se entregan un 70 % más de chunks y hay más mundo en marcha; con
los mismos chunks, como en Linux, baja. El límite para ir a 20 ticks por segundo son 50 ms.

De cada cosa por separado:

- **Aprender jugando (PGO)**: entre un 6 y un 9 % menos de procesador y, en Linux, 13 MB menos. Se queda.
- **AVX2 (`-v3`)**: con lo anterior, entre nada y un 3 % en terreno, y entre un 1 y un 15 % en criaturas. Se queda porque el
  panel la elige solo.
- **`mimalloc`**: nada de velocidad y 5 MB más en vacío y unos 25 con criaturas en Windows. Fuera.
- **Bajar la prioridad de los hilos de terreno**: nada. Fuera.
- **No guardar los chunks del borde, que solo tienen biomas**: un 2 % menos de disco, dentro del ruido. Fuera.

Sin medir: el servidor y el juego abiertos a la vez en el mismo PC.
