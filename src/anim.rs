//! Animaciones suaves: cada clave se acerca a su objetivo con una curva tipo resorte amortiguado
//! (rapida al principio, se frena al llegar), a 60 cuadros por segundo mientras haya algo moviendose.

use std::collections::HashMap;
use std::time::Instant;

/// Rapidez de las transiciones: mas alto es mas rapido. 16 equivale a unos 180 ms.
#[allow(dead_code)]
const RAPIDEZ: f32 = 16.0;

pub struct Anim {
    vals: HashMap<String, (f32, f32)>,
    /// Tramos con duracion fija: inicio, duracion en segundos, desde, hasta y curva.
    tramos: HashMap<String, Tramo>,
    ultimo: Instant,
}

#[derive(Clone, Copy)]
pub enum Curva {
    /// Arranca rapido y se posa (para abrir).
    Posar,
    /// Arranca lento y se va acelerando (para cerrar).
    Despegar,
}

#[derive(Clone, Copy)]
struct Tramo {
    inicio: Instant,
    dur: f32,
    desde: f32,
    hasta: f32,
    curva: Curva,
}

impl Tramo {
    fn t(&self) -> f32 {
        if self.dur <= 0.0 {
            return 1.0;
        }
        (self.inicio.elapsed().as_secs_f32() / self.dur).clamp(0.0, 1.0)
    }
    fn valor(&self) -> f32 {
        let t = self.t();
        let e = match self.curva {
            Curva::Posar => salida(t),
            Curva::Despegar => t * t * t,
        };
        self.desde + (self.hasta - self.desde) * e
    }
}

impl Default for Anim {
    fn default() -> Self {
        Self { vals: HashMap::new(), tramos: HashMap::new(), ultimo: Instant::now() }
    }
}

impl Anim {
    /// Cambia el objetivo de una clave (la animacion parte desde donde esta).
    pub fn ir(&mut self, k: &str, objetivo: f32) {
        let e = self.vals.entry(k.to_string()).or_insert((0.0, 0.0));
        e.1 = objetivo;
    }

    /// Fija el valor actual y el objetivo (para empezar una animacion desde cero).
    pub fn desde(&mut self, k: &str, actual: f32, objetivo: f32) {
        self.vals.insert(k.to_string(), (actual, objetivo));
    }

    /// Tramo por tiempo: va de donde esta (o de `desde`) a `hasta` en `ms` milisegundos con la curva dada.
    /// Si la clave ya se estaba moviendo, parte desde su valor actual para no saltar.
    pub fn tramo(&mut self, k: &str, desde: Option<f32>, hasta: f32, ms: f32, curva: Curva) {
        let actual = desde.unwrap_or_else(|| self.valor_o(k, if hasta < 0.5 { 1.0 } else { 0.0 }));
        // Si se interrumpe a medias, la duracion se acorta en proporcion a lo que falta.
        let falta = if desde.is_some() { 1.0 } else { (hasta - actual).abs().clamp(0.15, 1.0) };
        self.vals.remove(k);
        let ms = if crate::accesible::sin_animacion() { 0.0 } else { ms };
        self.tramos.insert(k.to_string(), Tramo { inicio: Instant::now(), dur: ms * falta / 1000.0, desde: actual, hasta, curva });
    }

    /// True si la clave tiene un tramo y ya llego al final.
    pub fn termino(&self, k: &str) -> bool {
        self.tramos.get(k).map(|t| t.t() >= 1.0).unwrap_or(true)
    }

    pub fn quitar(&mut self, k: &str) {
        self.tramos.remove(k);
        self.vals.remove(k);
    }

    /// Valor actual; si la clave no existe, `defecto`.
    pub fn valor_o(&self, k: &str, defecto: f32) -> f32 {
        if let Some(t) = self.tramos.get(k) {
            return t.valor();
        }
        self.vals.get(k).map(|v| v.0).unwrap_or(defecto)
    }

    pub fn valor(&self, k: &str) -> f32 {
        self.valor_o(k, 0.0)
    }

    /// Avanza un cuadro. Devuelve true si todavia hay algo en movimiento.
    pub fn paso(&mut self, rapidez: f32) -> bool {
        let dt = self.ultimo.elapsed().as_secs_f32().clamp(0.0, 0.05);
        self.ultimo = Instant::now();
        let f = if crate::accesible::sin_animacion() { 1.0 } else { 1.0 - (-rapidez.max(1.0) * dt).exp() };
        let mut activo = false;
        for v in self.vals.values_mut() {
            let falta = v.1 - v.0;
            if falta.abs() < 0.004 {
                v.0 = v.1;
            } else {
                v.0 += falta * f;
                activo = true;
            }
        }
        if self.tramos.values().any(|t| t.t() < 1.0) {
            activo = true;
        }
        // Las que llegaron a cero ya no hacen falta.
        self.vals.retain(|_, v| !(v.0 == 0.0 && v.1 == 0.0));
        activo
    }

    /// Reinicia el reloj (para que el primer cuadro no salte).
    pub fn despertar(&mut self) {
        self.ultimo = Instant::now();
    }
}

/// Curva de salida suave (para entradas de paneles).
pub fn salida(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

/// Resorte fisico (masa 1, rigidez y amortiguacion al estilo framer-motion). Se integra en pasos
/// fijos de 1/480 s, asi da lo mismo si la pantalla va a 60 o a 165 Hz: el movimiento es identico.
/// Al cambiar el objetivo a medio camino conserva su velocidad: nunca salta.
#[derive(Clone, Copy, Debug)]
pub struct Resorte {
    pub x: f32,
    pub v: f32,
    pub objetivo: f32,
    pub rigidez: f32,
    pub amort: f32,
    resto: f32,
}

impl Resorte {
    pub fn en(x: f32, rigidez: f32, amort: f32) -> Self {
        Self { x, v: 0.0, objetivo: x, rigidez, amort, resto: 0.0 }
    }

    pub fn ir(&mut self, objetivo: f32) {
        self.objetivo = objetivo;
    }

    pub fn fijar(&mut self, x: f32) {
        self.x = x;
        self.objetivo = x;
        self.v = 0.0;
    }

    pub fn quieto(&self) -> bool {
        self.x == self.objetivo && self.v == 0.0
    }

    /// Avanza `dt` segundos. `tol` es la distancia a la que se da por llegado (en sus unidades).
    pub fn paso(&mut self, dt: f32, tol: f32) {
        if self.quieto() {
            return;
        }
        if crate::accesible::sin_animacion() {
            return self.fijar(self.objetivo);
        }
        const H: f32 = 1.0 / 480.0;
        self.resto += dt.min(0.1);
        while self.resto >= H {
            self.resto -= H;
            let a = -self.rigidez * (self.x - self.objetivo) - self.amort * self.v;
            self.v += a * H;
            self.x += self.v * H;
        }
        if (self.x - self.objetivo).abs() < tol && self.v.abs() < tol * 10.0 {
            self.fijar(self.objetivo);
        }
    }
}
