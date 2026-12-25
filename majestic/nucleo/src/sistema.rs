//! Lo propio de cada sistema: abrir programas sin ventana, prioridad, no suspender el PC.
use crate::ajustes::Prioridad;
use std::process::{Child, Command};

/// Un programa que sigue vivo aunque se cierre quien lo abre, sin ventana de consola.
pub fn suelto(orden: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        use windows_sys::Win32::System::Threading::{CREATE_NEW_PROCESS_GROUP, CREATE_NO_WINDOW};
        orden.creation_flags(CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP);
        no_heredar_la_salida();
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        // SAFETY: entre fork y exec solo se llama a setsid, que se puede usar ahí.
        unsafe {
            orden.pre_exec(|| {
                libc::setsid();
                Ok(())
            });
        }
    }
}

/// Windows le pasa a cada programa que se abre todo lo heredable, también la salida de este: quien la estuviera leyendo
/// (`majestic-host-cli encender x | …`) no vería el final hasta que se cerrara el servidor.
#[cfg(windows)]
fn no_heredar_la_salida() {
    use windows_sys::Win32::{
        Foundation::{HANDLE_FLAG_INHERIT, SetHandleInformation},
        System::Console::{GetStdHandle, STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE},
    };
    for cual in [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
        // SAFETY: con un identificador que no vale (una ventana no los tiene) falla y no hace nada.
        unsafe { SetHandleInformation(GetStdHandle(cual), HANDLE_FLAG_INHERIT, 0) };
    }
}

/// Prepara cómo se abre el motor: sin ventana y en los hilos del procesador que se hayan elegido.
pub fn preparar_motor(orden: &mut Command, fijar_a: &[u16]) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        use windows_sys::Win32::System::Threading::{CREATE_NEW_PROCESS_GROUP, CREATE_NO_WINDOW};
        let _ = fijar_a;
        // Grupo propio: un Ctrl+C en la consola del guardián no apaga el motor por su cuenta.
        orden.creation_flags(CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        let fijar_a = fijar_a.to_vec();
        // SAFETY: entre fork y exec solo hay llamadas al sistema sobre memoria ya reservada.
        unsafe {
            orden.pre_exec(move || {
                libc::setpgid(0, 0);
                #[cfg(any(target_os = "linux", target_os = "android"))]
                if !fijar_a.is_empty() {
                    let mut cuales: libc::cpu_set_t = std::mem::zeroed();
                    for hilo in &fijar_a {
                        if usize::from(*hilo) < libc::CPU_SETSIZE as usize {
                            libc::CPU_SET(usize::from(*hilo), &mut cuales);
                        }
                    }
                    // Si ninguno vale, el sistema lo rechaza y corre en todos.
                    libc::sched_setaffinity(0, size_of::<libc::cpu_set_t>(), &raw const cuales);
                }
                Ok(())
            });
        }
    }
}

/// Lo que se le pone al motor ya abierto. Un fallo no impide que funcione: se devuelve para contarlo.
pub fn ajustar_motor(motor: &Child, prioridad: Prioridad, fijar_a: &[u16]) -> Result<(), String> {
    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::System::Threading::{
            ABOVE_NORMAL_PRIORITY_CLASS, BELOW_NORMAL_PRIORITY_CLASS, HIGH_PRIORITY_CLASS, NORMAL_PRIORITY_CLASS,
            PROCESS_POWER_THROTTLING_CURRENT_VERSION, PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
            PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION, PROCESS_POWER_THROTTLING_STATE, ProcessPowerThrottling,
            SetPriorityClass, SetProcessAffinityMask, SetProcessInformation,
        };
        let proceso = motor.as_raw_handle();
        let clase = match prioridad {
            Prioridad::Baja => BELOW_NORMAL_PRIORITY_CLASS,
            Prioridad::Automatica | Prioridad::Normal => NORMAL_PRIORITY_CLASS,
            Prioridad::Superior => ABOVE_NORMAL_PRIORITY_CLASS,
            Prioridad::Alta => HIGH_PRIORITY_CLASS,
        };
        let mut fallos = Vec::new();
        // SAFETY: el proceso es nuestro hijo y sigue abierto mientras viva `motor`.
        unsafe {
            if SetPriorityClass(proceso, clase) == 0 {
                fallos.push("la prioridad");
            }
            // Windows 11 manda lo que no tiene ventana a los núcleos lentos y le quita el reloj fino: aquí no.
            let estado = PROCESS_POWER_THROTTLING_STATE {
                Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
                ControlMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED
                    | PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION,
                StateMask: 0,
            };
            if SetProcessInformation(
                proceso,
                ProcessPowerThrottling,
                (&raw const estado).cast(),
                size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32,
            ) == 0
            {
                // Windows 10 no conoce lo del reloj: se le pide solo lo primero.
                let estado =
                    PROCESS_POWER_THROTTLING_STATE { ControlMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED, ..estado };
                SetProcessInformation(
                    proceso,
                    ProcessPowerThrottling,
                    (&raw const estado).cast(),
                    size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32,
                );
            }
            let mascara = fijar_a.iter().filter(|h| u32::from(**h) < usize::BITS).fold(0usize, |m, h| m | (1 << *h));
            if mascara != 0 && SetProcessAffinityMask(proceso, mascara) == 0 {
                fallos.push("los núcleos elegidos");
            }
        }
        if fallos.is_empty() { Ok(()) } else { Err(format!("Windows no dejó poner {}", fallos.join(" ni "))) }
    }
    #[cfg(unix)]
    {
        let _ = fijar_a;
        // Subir la prioridad en Linux pide permisos: con los de siempre, solo se puede bajar.
        let valor = match prioridad {
            Prioridad::Baja => 10,
            Prioridad::Automatica | Prioridad::Normal => 0,
            Prioridad::Superior => -5,
            Prioridad::Alta => -10,
        };
        if valor == 0 {
            return Ok(());
        }
        // SAFETY: solo cambia la prioridad de nuestro hijo.
        let bien = unsafe { libc::setpriority(libc::PRIO_PGRP, motor.id(), valor) } == 0;
        if bien || valor > 0 {
            Ok(())
        } else {
            Err("Linux solo deja subir la prioridad con permisos de administrador (CAP_SYS_NICE)".into())
        }
    }
}

/// Mientras viva, Windows no suspende el PC (la pantalla sí se apaga). En otros sistemas no hace nada: un servidor
/// Linux no se suspende solo.
pub struct Despierto(());

impl Despierto {
    pub fn nuevo() -> Self {
        #[cfg(windows)]
        {
            use windows_sys::Win32::System::Power::{ES_CONTINUOUS, ES_SYSTEM_REQUIRED, SetThreadExecutionState};
            // SAFETY: solo cambia el estado de energía de este hilo.
            unsafe { SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED) };
        }
        Self(())
    }
}

impl Drop for Despierto {
    fn drop(&mut self) {
        #[cfg(windows)]
        {
            use windows_sys::Win32::System::Power::{ES_CONTINUOUS, SetThreadExecutionState};
            // SAFETY: como arriba; deshace lo puesto en este hilo.
            unsafe { SetThreadExecutionState(ES_CONTINUOUS) };
        }
    }
}

/// Baja la prioridad de este hilo: lo que hace no debe notarse en el juego (copias).
pub fn hilo_de_fondo() {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Threading::{
            GetCurrentThread, SetThreadPriority, THREAD_MODE_BACKGROUND_BEGIN,
        };
        // SAFETY: es este hilo.
        unsafe { SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_BEGIN) };
    }
    #[cfg(any(target_os = "linux", target_os = "android"))]
    {
        // SAFETY: en Linux la prioridad es de cada hilo y 0 es este.
        unsafe { libc::setpriority(libc::PRIO_PROCESS, 0, 15) };
    }
}

/// Reemplaza la espera de un hijo que ya no nos importa: en Unix, sin esto quedaría como zombi.
pub fn olvidar(mut hijo: Child) {
    std::thread::spawn(move || {
        let _ = hijo.wait();
    });
}
