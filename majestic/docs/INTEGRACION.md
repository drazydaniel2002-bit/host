# Meter Majestic Host en Majestic Launcher

El panel es una biblioteca (`majestic-host-panel`) y `MajesticHost.exe` solo la abre en su ventana. El launcher pone la
misma vista como una sección más. `panel/examples/dentro.rs` es un programa entero que lo hace:

```bash
cargo run -p majestic-host-panel --example dentro
```

## Los pasos

1. **La dependencia**, en `launcher/Cargo.toml`, fijada a un commit:

   ```toml
   majestic-host-panel = { git = "https://github.com/drazydaniel2002-bit/host", rev = "<commit>" }
   majestic-host-nucleo = { git = "https://github.com/drazydaniel2002-bit/host", rev = "<commit>" }
   ```

   Los dos usan `gpui-fast` 0.1.15. Si se sube en uno, se sube en el otro: con versiones distintas, una vista del panel no
   entra en una ventana del launcher.

2. **Los recursos.** El `AssetSource` del launcher (`launcher/src/blocks.rs`) le pasa al panel lo suyo, junto a lo que ya
   hace con `majestic/`:

   ```rust
   if path.starts_with("majestic-host/") {
       return Ok(majestic_host_panel::recursos::cargar(path).map(Cow::Borrowed));
   }
   ```

3. **El guardián.** Cada servidor lo lleva un proceso aparte, para que siga encendido al cerrar el launcher. Es el propio
   launcher abierto con `guardian <id>`, y va lo primero de `main`, antes de mirar si ya hay otro launcher abierto:

   ```rust
   let argumentos: Vec<String> = std::env::args().skip(1).collect();
   if argumentos.first().is_some_and(|a| a == "guardian") {
       return majestic_host_nucleo::cli::ejecutar(&argumentos);
   }
   ```

4. **La vista**, creada una vez y guardada en el estado del launcher:

   ```rust
   majestic_host_panel::preparar(cx)?; // las letras, una vez
   let host = cx.new(|cx| Panel::nuevo(Opciones { dentro: true, programa: std::env::current_exe()? }, window, cx));
   ```

   Con `dentro: true` no pone ni la marca ni los botones de la ventana. Necesita unos 1000 px de ancho.

5. **El acento** que elija el jugador: `majestic_host_panel::tema::usar(id)` con los mismos nombres del launcher.

## Lo que ya queda resuelto

- **Licencias.** El launcher y el panel son LGPL. El motor es GPL, pero es otro programa: se baja aparte, se abre como
  proceso y se habla con él por su entrada y su salida.
- **Los mismos servidores.** `MajesticHost.exe` y el launcher usan la misma carpeta de datos, y se pueden tener los dos
  abiertos: el guardián atiende a varios a la vez.
- **Minecraft.** El motor y Majestic Edition van en la 26.4.1. Al subir uno, hay que subir el otro o los jugadores no podrán
  entrar en su propio servidor.

## Lo que hay que decidir al hacerlo

- **Jugar en él con un clic**: la dirección es `localhost:<puerto>`, y el launcher ya sabe abrir el juego en un servidor.
- **La actualización del launcher** cambia su `.exe`. En Windows no se puede borrar mientras un guardián lo use; sí
  renombrar, y el guardián sigue hasta que se apague su servidor.
