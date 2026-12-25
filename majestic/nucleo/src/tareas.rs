//! Cuándo toca cada tarea programada.
use crate::ajustes::{Cuando, Tarea};
use chrono::{DateTime, Duration, Local, NaiveDateTime, TimeZone};

/// Las tareas de un servidor encendido, cada una con su próxima vez.
#[derive(Default)]
pub struct Reloj {
    tareas: Vec<(Tarea, NaiveDateTime)>,
}

fn proxima(cuando: &Cuando, desde: NaiveDateTime) -> NaiveDateTime {
    match *cuando {
        Cuando::CadaMin(min) => desde + Duration::minutes(i64::from(min.max(1))),
        Cuando::Diaria { hora, minuto } => {
            let hoy = desde.date().and_hms_opt(u32::from(hora.min(23)), u32::from(minuto.min(59)), 0).unwrap_or(desde);
            if hoy > desde { hoy } else { hoy + Duration::days(1) }
        }
    }
}

impl Reloj {
    /// Las pone en hora. Las que ya estaban igual conservan su próxima vez: cambiar un ajuste no las retrasa.
    pub fn poner(&mut self, tareas: &[Tarea], ahora: NaiveDateTime) {
        let mut antes = std::mem::take(&mut self.tareas);
        self.tareas = tareas
            .iter()
            .filter(|t| t.activa)
            .map(|t| {
                let vez = antes
                    .iter()
                    .position(|(vieja, _)| vieja == t)
                    .map_or_else(|| proxima(&t.cuando, ahora), |i| antes.swap_remove(i).1);
                (t.clone(), vez)
            })
            .collect();
    }

    /// Las que tocan ya. Si el PC estuvo suspendido, cada una sale una sola vez, no todas las que se perdió.
    pub fn tocan(&mut self, ahora: NaiveDateTime) -> Vec<Tarea> {
        let mut salen = Vec::new();
        for (tarea, vez) in &mut self.tareas {
            if *vez <= ahora {
                *vez = proxima(&tarea.cuando, ahora);
                salen.push(tarea.clone());
            }
        }
        salen
    }
}

/// La hora del PC, sin zona.
pub fn ahora() -> NaiveDateTime {
    Local::now().naive_local()
}

/// Segundos desde 1970 → hora del PC, para enseñarla.
pub fn hora_local(segundos: u64) -> String {
    Local
        .timestamp_opt(segundos as i64, 0)
        .single()
        .map(|t: DateTime<Local>| t.format("%d/%m %H:%M").to_string())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ajustes::Accion;

    fn hora(texto: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(texto, "%Y-%m-%d %H:%M:%S").unwrap()
    }

    fn tarea(cuando: Cuando) -> Tarea {
        Tarea { activa: true, cuando, accion: Accion::Copia }
    }

    #[test]
    fn la_diaria_sale_una_vez_al_dia() {
        let mut reloj = Reloj::default();
        let diaria = [tarea(Cuando::Diaria { hora: 5, minuto: 0 })];
        reloj.poner(&diaria, hora("2026-12-25 04:59:58"));
        assert!(reloj.tocan(hora("2026-12-25 04:59:59")).is_empty());
        assert_eq!(reloj.tocan(hora("2026-12-25 05:00:00")).len(), 1);
        assert!(reloj.tocan(hora("2026-12-25 05:00:01")).is_empty());
        assert!(reloj.tocan(hora("2026-12-26 04:59:59")).is_empty());
        assert_eq!(reloj.tocan(hora("2026-12-26 05:00:03")).len(), 1);
    }

    #[test]
    fn tras_suspender_el_pc_sale_una_vez_y_cambiar_ajustes_no_la_retrasa() {
        let mut reloj = Reloj::default();
        let cada = tarea(Cuando::CadaMin(10));
        reloj.poner(std::slice::from_ref(&cada), hora("2026-12-25 10:00:00"));
        reloj.poner(&[cada, tarea(Cuando::CadaMin(60))], hora("2026-12-25 10:09:00"));
        assert_eq!(reloj.tocan(hora("2026-12-25 10:10:00")).len(), 1);
        assert_eq!(reloj.tocan(hora("2026-12-25 18:00:00")).len(), 2);
        assert!(reloj.tocan(hora("2026-12-25 18:00:01")).is_empty());
    }

    #[test]
    fn apagada_no_sale() {
        let mut reloj = Reloj::default();
        let mut t = tarea(Cuando::CadaMin(1));
        t.activa = false;
        reloj.poner(&[t], hora("2026-12-25 10:00:00"));
        assert!(reloj.tocan(hora("2026-12-26 10:00:00")).is_empty());
    }
}
