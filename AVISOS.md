# Avisos y licencias

Majestic Host es software libre. Aquí está de dónde sale cada parte, bajo qué licencia va y qué se le ha cambiado, como
piden esas licencias.

## Majestic Core, el motor

`Cargo.toml`, `crates/`, `tools/` y `assets/`. Licencia **GPL-3.0** ([LICENSE](LICENSE)).

Es una versión modificada de [Pumpkin](https://github.com/Pumpkin-MC/Pumpkin), © sus autores, a partir de su commit
`731287dd6026db5f6c08bdb7b02aa05897bc4307`. El historial de este repositorio conserva todos sus commits con sus autores.
Lo cambiado desde entonces (desde el 24 de diciembre de 2026) está en el historial y resumido en
[majestic/docs/MOTOR.md](majestic/docs/MOTOR.md). Majestic Core no es un producto de los autores de Pumpkin ni tiene su
respaldo: los fallos de esta versión se avisan aquí, no a ellos.

El código fuente de cada motor publicado es el de este repositorio en el commit que dice su Release.

- `crates/pumpkin-plugin-api` y `crates/pumpkin-plugin-wit`: MIT o Apache-2.0, a elegir.
- Datos de Minecraft, tablas de Bedrock de GeyserMC (MIT) y etiquetas comunes: [assets/NOTICE.md](assets/NOTICE.md).

## Panel y núcleo de Majestic Host

`majestic/`. Licencia **LGPL-3.0 o posterior** ([majestic/LICENSE](majestic/LICENSE)). Son programas aparte del motor: lo abren como proceso y hablan
con él por su entrada y su salida.

## El puente de plugins de Paper

Se instala aparte y solo si se pide. Es una versión modificada de
[PatchBukkit](https://github.com/Pumpkin-MC/PatchBukkit) (**GPL-3.0**), © sus autores, y baja
[Paper](https://github.com/PaperMC/Paper) (GPL-3.0) de su sitio oficial. Lleva también Java, de
[Eclipse Temurin](https://adoptium.net/) (GPL-2.0 con la excepción de Classpath).

## Minecraft

NOT AN OFFICIAL MINECRAFT PRODUCT. NOT APPROVED BY OR ASSOCIATED WITH MOJANG OR MICROSOFT.
