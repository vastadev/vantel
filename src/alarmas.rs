//! Temporizador, cronometro, pomodoro y alarmas.

use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq)]
pub enum Fase {
    Trabajo,
    Descanso,
    DescansoLargo,
}

impl Fase {
    pub fn nombre(&self) -> &'static str {
        match self {
            Fase::Trabajo => crate::i18n::tr("Concentración"),
            Fase::Descanso => crate::i18n::tr("Descanso corto"),
            Fase::DescansoLargo => crate::i18n::tr("Descanso largo"),
        }
    }
}

/// Cuenta hacia atras que se puede pausar.
#[derive(Clone, Copy)]
pub struct Cuenta {
    pub fin: Option<Instant>,
    pub restante_pausado: Option<Duration>,
    pub total: Duration,
}

impl Cuenta {
    pub fn nueva(seg: u64) -> Self {
        Self { fin: Some(Instant::now() + Duration::from_secs(seg)), restante_pausado: None, total: Duration::from_secs(seg) }
    }

    pub fn restante(&self) -> Duration {
        match (self.fin, self.restante_pausado) {
            (_, Some(r)) => r,
            (Some(f), None) => f.saturating_duration_since(Instant::now()),
            _ => Duration::ZERO,
        }
    }

    pub fn pausada(&self) -> bool {
        self.restante_pausado.is_some()
    }

    pub fn alternar(&mut self) {
        match self.restante_pausado.take() {
            Some(r) => self.fin = Some(Instant::now() + r),
            None => self.restante_pausado = Some(self.restante()),
        }
    }

    pub fn terminada(&self) -> bool {
        !self.pausada() && self.restante().is_zero()
    }
}

#[derive(Default)]
pub struct Reloj {
    pub pestana: u8,
    pub temporizador: Option<Cuenta>,
    pub crono_inicio: Option<Instant>,
    pub crono_acumulado: Duration,
    pub vueltas: Vec<Duration>,
    pub pomodoro: Option<(Fase, Cuenta, u32)>,
    /// Ultimo minuto (dia*1440+min) en que sono cada alarma, para no repetir.
    pub sonadas: Vec<(usize, u32)>,
    /// Aviso pendiente de mostrar: (titulo, texto)
    pub aviso: Option<(String, String)>,
    pub sonando: bool,
    pub pospuesta: Option<(Instant, String)>,
    /// Minutos elegidos para el temporizador personalizado.
    pub ajuste_tmr: u32,
    /// Hora y minuto elegidos para una alarma nueva (None = ahora + 5 min).
    pub ajuste_alarma: Option<(u32, u32)>,
    /// Alarmas de una sola vez que ya sonaron (se borran de la configuracion).
    pub una_vez: Vec<usize>,
}

impl Reloj {
    pub fn crono(&self) -> Duration {
        self.crono_acumulado + self.crono_inicio.map(|i| i.elapsed()).unwrap_or_default()
    }

    pub fn crono_corriendo(&self) -> bool {
        self.crono_inicio.is_some()
    }

    pub fn crono_alternar(&mut self) {
        match self.crono_inicio.take() {
            Some(i) => self.crono_acumulado += i.elapsed(),
            None => self.crono_inicio = Some(Instant::now()),
        }
    }

    pub fn crono_reiniciar(&mut self) {
        self.crono_inicio = None;
        self.crono_acumulado = Duration::ZERO;
        self.vueltas.clear();
    }

    pub fn vuelta(&mut self) {
        if self.crono_corriendo() {
            self.vueltas.insert(0, self.crono());
            self.vueltas.truncate(6);
        }
    }

    /// Algo en curso (para mostrarlo en la barra y refrescar seguido).
    pub fn activo(&self) -> bool {
        self.temporizador.is_some() || self.crono_corriendo() || self.pomodoro.as_ref().map(|p| !p.1.pausada()).unwrap_or(false)
    }

    /// Revisa temporizador, pomodoro y alarmas. `alarmas`: (indice, hora, minuto, dias, activa, nombre).
    pub fn revisar(&mut self, cfg: &crate::config::Alarmas, dia_semana: u8, hora: u32, minuto: u32, dia_anio: u32) {
        if let Some(t) = self.temporizador {
            if t.terminada() {
                self.temporizador = None;
                self.aviso = Some((crate::i18n::tr("Temporizador").into(), crate::i18n::fmt("Terminaron los {}.", &[&texto_duracion(t.total)])));
            }
        }
        if let Some((fase, c, ciclos)) = self.pomodoro {
            if c.terminada() {
                let (sig, n) = match fase {
                    Fase::Trabajo if (ciclos + 1) % 4 == 0 => (Fase::DescansoLargo, ciclos + 1),
                    Fase::Trabajo => (Fase::Descanso, ciclos + 1),
                    _ => (Fase::Trabajo, ciclos),
                };
                let min = match sig {
                    Fase::Trabajo => cfg.pomodoro_trabajo,
                    Fase::Descanso => cfg.pomodoro_descanso,
                    Fase::DescansoLargo => cfg.pomodoro_descanso_largo,
                };
                self.pomodoro = Some((sig, Cuenta::nueva(min as u64 * 60), n));
                self.aviso = Some(("Pomodoro".into(), crate::i18n::fmt("{} terminó. Ahora: {} ({} min).", &[&fase.nombre(), &sig.nombre(), &min])));
            }
        }
        if let Some((t, nombre)) = self.pospuesta.clone() {
            if Instant::now() >= t {
                self.pospuesta = None;
                self.aviso = Some((nombre, crate::i18n::tr("Alarma pospuesta.").into()));
            }
        }
        let marca = dia_anio * 1440 + hora * 60 + minuto;
        for (i, a) in cfg.alarmas.iter().enumerate() {
            if !a.activa || a.hora != hora || a.minuto != minuto {
                continue;
            }
            if !a.dias.is_empty() && !a.dias.contains(&dia_semana) {
                continue;
            }
            if self.sonadas.iter().any(|(j, m)| *j == i && *m == marca) {
                continue;
            }
            self.sonadas.retain(|(j, _)| *j != i);
            self.sonadas.push((i, marca));
            if a.dias.is_empty() {
                self.una_vez.push(i);
            }
            self.aviso = Some((a.nombre.clone(), crate::i18n::fmt("Son las {}.", &[&format!("{hora:02}:{minuto:02}")])));
        }
    }

    /// Ajusta los indices recordados despues de borrar la alarma `i`.
    pub fn alarma_borrada(&mut self, i: usize) {
        self.sonadas.retain(|(j, _)| *j != i);
        for (j, _) in self.sonadas.iter_mut() {
            if *j > i {
                *j -= 1;
            }
        }
    }

    pub fn iniciar_pomodoro(&mut self, cfg: &crate::config::Alarmas) {
        self.pomodoro = Some((Fase::Trabajo, Cuenta::nueva(cfg.pomodoro_trabajo as u64 * 60), 0));
    }
}

pub fn reloj_mm_ss(d: Duration) -> String {
    let s = d.as_secs();
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, (s % 3600) / 60, s % 60)
    } else {
        format!("{:02}:{:02}", s / 60, s % 60)
    }
}

pub fn crono_txt(d: Duration) -> String {
    let cs = d.subsec_millis() / 10;
    format!("{}.{cs:02}", reloj_mm_ss(d))
}

pub fn texto_duracion(d: Duration) -> String {
    let m = d.as_secs() / 60;
    let s = d.as_secs() % 60;
    match (m, s) {
        (0, s) => crate::i18n::fmt("{} segundos", &[&s]),
        (m, 0) => crate::i18n::fmt("{} minutos", &[&m]),
        (m, s) => format!("{m} min {s} s"),
    }
}

/// Sonido de aviso de Windows (no bloquea).
pub fn sonar() {
    unsafe {
        let _ = windows::Win32::Media::Audio::PlaySoundW(windows::core::w!("SystemExclamation"), None, windows::Win32::Media::Audio::SND_ALIAS | windows::Win32::Media::Audio::SND_ASYNC);
    }
}
