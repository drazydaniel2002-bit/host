# Majestic Host por dentro

La raíz del repo es **Pumpkin** con su historial entero y unos pocos cambios nuestros (`docs/MOTOR.md`). Todo lo demás
está en esta carpeta, que es un espacio de trabajo de Cargo aparte: así ponerse al día con Pumpkin casi no choca, y el
panel no arrastra las dependencias del motor.

## Tres piezas, tres procesos

```
MajesticHost.exe (panel)  ──órdenes y medidas──▶  guardián  ──stdin/stdout──▶  motor (Pumpkin)
   se puede cerrar            127.0.0.1 + clave     uno por servidor              uno por servidor
```

- **El motor** es un programa aparte. Si se cae, no se lleva el panel; y su GPL no alcanza al panel ni al launcher.
- **El guardián** (`MajesticHost.exe guardian <id>`, sin ventana) lo enciende, lo vigila, hace las copias y las tareas, y
  pide el puerto al router. Si el servidor está apagado y no hay nadie conectado, se cierra solo. Si alguien lo mata, el
  motor nota que se queda solo, guarda el mundo y sale.
- **El panel** solo mira y manda. Puede haber varios a la vez (el panel y el launcher, por ejemplo).

El guardián escucha en `127.0.0.1` en un puerto al azar y pide una clave que está en `guardian.json`, en la carpeta del
servidor. Los mensajes son JSON, uno por línea: `nucleo/src/protocolo.rs`.

## Dónde guarda las cosas

`%LOCALAPPDATA%\majestic-host` en Windows y `~/.local/share/majestic-host` en Linux (`MAJESTIC_HOST_DATOS` lo cambia):
`servidores/<id>/` (con `pumpkin.toml`, que es de Pumpkin, y `majestic.toml`, que es nuestro), `copias/<id>/` y `motor/`.

## Trabajar en ello

```bash
cd majestic
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo run -p majestic-host-panel
```

Con `MAJESTIC_HOST_MOTOR=<ruta>` se usa un motor que hayas compilado tú en vez de bajarlo. En Linux el panel necesita las
bibliotecas que instala `.github/workflows/panel.yml`.

`bash ci/probar.sh <majestic-host-cli>` monta un servidor de verdad en una carpeta temporal: lo enciende, le manda un
comando, lo copia, lo tira para ver que vuelve solo, vuelve a la copia y lo borra. GitHub Actions lo hace en Windows y en
Linux antes de publicar.

GPUI va en la misma versión que en Majestic Launcher (`Cargo.lock` salió del suyo). Si se sube, se sube en los dos.

## Publicar

Al llegar a `main`:

| Workflow | Release | Qué deja |
|---|---|---|
| `motor.yml` | `motor` | el motor de Windows y Linux, normal y AVX2, y su ficha `motor.json` |
| `panel.yml` | `majestic-host` | `MajesticHost.exe` |

El panel mira `motor.json`, elige el que toca y comprueba su SHA-256 al bajarlo.

## Ponerse al día con Pumpkin

```bash
git remote add upstream https://github.com/Pumpkin-MC/Pumpkin
git fetch upstream master
git merge upstream/master
```

1. Si vuelven `.github/workflows`, `CODEOWNERS` o `dependabot.yml` de Pumpkin, se quitan: publicarían en sus sitios y
   avisarían a su gente.
2. En los choques, `docs/MOTOR.md` dice qué es nuestro y para qué.
3. Si Pumpkin cambia sus opciones: enciende el motor nuevo en una carpeta vacía, copia el `pumpkin.toml` que escribe a
   `nucleo/datos/pumpkin.defecto.toml` y pon las opciones nuevas en `nucleo/src/configuracion/catalogo.rs`. Las
   pruebas del núcleo dicen si falta o sobra alguna.
4. Mide antes y después con `tools/majestic-banco`.
