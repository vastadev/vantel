//! Vantel Design System: los valores con que se construye toda la interfaz, en un solo lugar.
//!
//! Los colores salen del tema (`tema.rs`); aqui viven las medidas, la letra, el movimiento, las capas
//! de estado y la profundidad. Las ventanas (egui, `kit.rs`) y las superficies dibujadas con Direct2D
//! (barra, notch, dock) usan estos mismos numeros, asi un boton mide y se mueve igual en todas partes.
//!
//! Reglas:
//! - Separaciones en la escala de 4 y 8. Nada de 5, 7 ni 13.
//! - Cuatro radios: control, tarjeta, panel y ventana. Los anidados restan el margen (radio interno = externo - margen).
//! - Seis tamanos de letra. El peso marca la jerarquia antes que el tamano.
//! - El movimiento dura entre 120 y 220 ms y desaparece si Windows pide no animar.
//! - Los estados se dibujan con capas de la tinta del tema sobre la superficie, no con colores nuevos.

// Es el catalogo completo de la escala: algunos valores todavia no los usa ninguna ventana.
#![allow(dead_code)]

/// Escala de separaciones (px logicos).
pub mod espacio {
    pub const XXS: f32 = 2.0;
    pub const XS: f32 = 4.0;
    pub const S: f32 = 8.0;
    pub const M: f32 = 12.0;
    pub const L: f32 = 16.0;
    pub const XL: f32 = 24.0;
    pub const XXL: f32 = 32.0;
    pub const XXXL: f32 = 48.0;
}

/// Radios de las esquinas.
pub mod radio {
    /// Botones, entradas, segmentos, filas de listas.
    pub const CONTROL: u8 = 8;
    /// Tarjetas y grupos de opciones.
    pub const TARJETA: u8 = 12;
    /// Paneles flotantes, menus y desplegables.
    pub const PANEL: u8 = 14;
    /// Ventanas y dialogos.
    pub const VENTANA: u8 = 16;
    /// Lo interno de algo con margen `m`: sigue la curva de afuera.
    pub const fn interno(externo: u8, m: u8) -> u8 {
        externo.saturating_sub(m)
    }
}

/// Alturas de los controles.
pub mod alto {
    /// Control compacto (barras de herramientas densas, chips).
    pub const COMPACTO: f32 = 28.0;
    /// Control normal: botones, entradas, segmentos.
    pub const CONTROL: f32 = 32.0;
    /// Fila de lista o de menu lateral.
    pub const FILA: f32 = 36.0;
    /// Accion grande (dialogos, estados vacios).
    pub const GRANDE: f32 = 40.0;
}

/// Escala tipografica. Inter o Segoe UI Variable, segun el tema.
pub mod tipo {
    /// Pies, contadores, atajos.
    pub const NOTA: f32 = 11.5;
    /// Ayudas y texto secundario.
    pub const CHICO: f32 = 12.5;
    /// Texto de lectura y controles.
    pub const CUERPO: f32 = 14.0;
    /// Titulo de grupo o de tarjeta.
    pub const SUBTITULO: f32 = 16.0;
    /// Titulo de seccion.
    pub const TITULO: f32 = 20.0;
    /// Titulo de la ventana o del estado vacio.
    pub const PORTADA: f32 = 26.0;
    /// Tracking de los rotulos en mayusculas (em).
    pub const RASTREO_ROTULO: f32 = 0.06;
}

/// Opacidades de las capas de estado, sobre la superficie y con la tinta del tema.
pub mod capa {
    /// Mouse encima.
    pub const ENCIMA: f32 = 0.06;
    /// Presionado.
    pub const PRESIONADO: f32 = 0.11;
    /// Elegido (fila activa, pestana actual).
    pub const ELEGIDO: f32 = 0.09;
    /// Relleno de un control en reposo.
    pub const CONTROL: f32 = 0.06;
    /// Borde fino de separacion.
    pub const BORDE: f32 = 0.10;
    /// Borde de un control enfocado o de un elemento que debe destacar.
    pub const BORDE_FUERTE: f32 = 0.20;
    /// Lo desactivado se ve con esta fuerza.
    pub const APAGADO: f32 = 0.40;
    /// Velo detras de un dialogo.
    pub const VELO: f32 = 0.42;
}

/// Duraciones del movimiento (segundos).
pub mod movimiento {
    /// Hover, foco, cambio de color.
    pub const RAPIDO: f32 = 0.12;
    /// Selecciones, interruptores, pestanas.
    pub const NORMAL: f32 = 0.16;
    /// Paneles, menus y dialogos que aparecen.
    pub const AMPLIO: f32 = 0.22;

    /// La duracion pedida, o cero si Windows pide no animar.
    pub fn dur(s: f32) -> f32 {
        if crate::accesible::sin_animacion() { 0.0 } else { s }
    }

    /// Curva de salida suave (ease-out cubic) para lo que entra.
    pub fn salida(t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        1.0 - (1.0 - t).powi(3)
    }

    /// Curva estandar (ease-in-out) para lo que se desplaza.
    pub fn estandar(t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        if t < 0.5 { 4.0 * t * t * t } else { 1.0 - (-2.0 * t + 2.0).powi(3) / 2.0 }
    }
}

/// Profundidad: cada nivel es una sombra mas larga y mas suave.
pub mod elevacion {
    /// (desplazamiento y, desenfoque, opacidad en oscuro, opacidad en claro).
    pub const NIVELES: [(f32, f32, f32, f32); 4] = [
        // 0: pegado a la superficie.
        (0.0, 0.0, 0.0, 0.0),
        // 1: tarjetas que se levantan al pasar el mouse.
        (1.0, 6.0, 0.28, 0.06),
        // 2: menus, desplegables, tooltips.
        (6.0, 20.0, 0.38, 0.10),
        // 3: dialogos y paneles grandes.
        (14.0, 36.0, 0.46, 0.14),
    ];

    /// Sombra de egui para el nivel `n`.
    pub fn sombra(n: usize, claro: bool) -> eframe::egui::Shadow {
        let (y, b, oscura, clara) = NIVELES[n.min(3)];
        let a = if claro { clara } else { oscura } * crate::aspecto::fuerza_sombra();
        eframe::egui::Shadow { offset: [0, y as i8], blur: b as u8, spread: 0, color: eframe::egui::Color32::from_black_alpha((a * 255.0) as u8) }
    }
}

/// Anillo de foco del teclado: grosor y separacion del control.
pub mod foco {
    pub const GROSOR: f32 = 2.0;
    pub const SEPARACION: f32 = 2.0;
}

#[cfg(test)]
mod pruebas {
    use super::*;

    /// Toda la escala de separaciones cae en multiplos de 4 (salvo el minimo de 2).
    #[test]
    fn escala_de_cuatro() {
        for v in [espacio::XS, espacio::S, espacio::M, espacio::L, espacio::XL, espacio::XXL, espacio::XXXL] {
            assert_eq!(v % 4.0, 0.0, "{v}");
        }
        for v in [alto::COMPACTO, alto::CONTROL, alto::FILA, alto::GRANDE] {
            assert_eq!(v % 4.0, 0.0, "{v}");
        }
    }

    /// El movimiento queda entre 120 y 220 ms.
    #[test]
    fn duraciones_en_rango() {
        for d in [movimiento::RAPIDO, movimiento::NORMAL, movimiento::AMPLIO] {
            assert!((0.12..=0.22).contains(&d), "{d}");
        }
        assert_eq!(movimiento::salida(1.0), 1.0);
        assert_eq!(movimiento::estandar(0.0), 0.0);
        assert!((movimiento::estandar(0.5) - 0.5).abs() < 1e-6);
    }

    /// Los radios van de menor a mayor y el interno nunca pasa de cero.
    #[test]
    fn radios_ordenados() {
        assert!(radio::CONTROL < radio::TARJETA && radio::TARJETA < radio::PANEL && radio::PANEL < radio::VENTANA);
        assert_eq!(radio::interno(radio::TARJETA, 4), 8);
        assert_eq!(radio::interno(4, 8), 0);
    }
}
