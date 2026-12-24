//! Adaptación del lector binario de cim2dwg. Las coordenadas internas son
//! pulgadas incluso si la unidad de visualización del fichero es 'M'.
use super::{Affine2D, Vec2};
use std::collections::HashMap;
use std::f64::consts::TAU;

pub(super) struct Drawing {
    pub layers: Vec<Layer>,
    pub blocks: HashMap<String, Vec<Layer>>,
    pub construction: usize,
}

pub(super) struct Layer {
    pub name: String,
    pub entities: Vec<(u16, Entity)>,
}

pub(super) enum Entity {
    Insert(String, Affine2D),
    Line(Vec2, Vec2),
    Arc {
        center: Vec2,
        radius: f64,
        start: f64,
        sweep: f64,
    },
    Text {
        pos: Vec2,
        height: f64,
        text: String,
        leader: Option<(Vec2, Vec2)>,
    },
}

struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
    records: usize,
    construction: usize,
}

pub(super) fn parse(data: &[u8]) -> Result<Drawing, String> {
    let mut r = Reader {
        data,
        pos: 0,
        records: 0,
        construction: 0,
    };
    if r.take(5)? != [1, 15, 2, 0, 15] {
        return Err("Cabecera no reconocida. Se esperaba un dibujo de CimPACK.".into());
    }
    r.take(28 + 8 + 9)?; // fecha, versión y compilación
    if !matches!(r.byte()?, b'M' | b'I') {
        return Err("Unidad de visualización desconocida.".into());
    }
    r.take(16)?; // altura y ángulo de texto predeterminados
    r.font()?;
    let layers = r.layers()?;
    let mut blocks = HashMap::new();
    // Tras las definiciones vienen las variables y, en ocasiones, un GIF.
    // No se interpretan como geometría ni se necesita la miniatura para abrir.
    while data[r.pos..].starts_with(&[1]) && !data[r.pos..].starts_with(b"\x01VARIABLES") {
        r.byte()?;
        let name = r.string(255)?;
        if name.is_empty() || blocks.insert(name, r.layers()?).is_some() {
            return Err("Bloque sin nombre o duplicado.".into());
        }
    }
    Ok(Drawing {
        layers,
        blocks,
        construction: r.construction,
    })
}

fn latin1(bytes: &[u8]) -> String {
    bytes
        .iter()
        .take_while(|&&b| b != 0)
        .map(|&b| char::from(b))
        .collect()
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
        let bytes = self.data[self.pos..]
            .get(..n)
            .ok_or_else(|| format!("Archivo incompleto en 0x{:x}.", self.pos))?;
        self.pos += n;
        Ok(bytes)
    }

    fn byte(&mut self) -> Result<u8, String> {
        Ok(self.take(1)?[0])
    }

    fn word(&mut self) -> Result<u16, String> {
        Ok(u16::from_le_bytes(self.take(2)?.try_into().unwrap()))
    }

    fn number(&mut self) -> Result<f64, String> {
        let v = f64::from_le_bytes(self.take(8)?.try_into().unwrap());
        if !v.is_finite() {
            return Err(format!("Valor no válido en 0x{:x}.", self.pos - 8));
        }
        Ok(v)
    }

    fn point(&mut self) -> Result<Vec2, String> {
        Ok(Vec2::new(self.number()?, self.number()?))
    }

    fn string(&mut self, max: usize) -> Result<String, String> {
        let n = self.data[self.pos..]
            .iter()
            .take(max + 1)
            .position(|&b| b == 0)
            .ok_or_else(|| format!("Texto demasiado largo o incompleto en 0x{:x}.", self.pos))?;
        Ok(latin1(self.take(n + 1)?))
    }

    fn font(&mut self) -> Result<(), String> {
        self.take(12)?; // estilo
        let len = self.word()?;
        self.take(len as usize)?;
        Ok(())
    }

    // Los puentes modifican la cuchilla física, no el eje del vector.
    // El contador con signo distingue los automáticos de los manuales.
    fn rule(&mut self) -> Result<(), String> {
        self.take(4)?; // ancho
        let mode = self.byte()? as i8;
        self.take(1 + 4)?;
        if mode != 0 {
            self.take(8)?;
            if mode < 0 {
                self.take(9 * mode.unsigned_abs() as usize)?;
            }
        }
        Ok(())
    }

    fn layers(&mut self) -> Result<Vec<Layer>, String> {
        let mut layers = Vec::new();
        loop {
            let raw = self.take(12)?;
            if raw == [0; 12] {
                return Ok(layers);
            }
            let name = latin1(raw).trim_end().to_owned();
            let mut entities = Vec::new();
            // Cada capa termina en un único cero. La tabla exige otros 12.
            while self.data.get(self.pos) != Some(&0) {
                let offset = self.pos;
                let tag = self.word()?;
                let code = self.word()?;
                let flags = self.word()?;
                self.take(4)?; // identificador local
                self.records += 1;
                if self.records > 500_000 {
                    return Err("Demasiadas entidades.".into());
                }
                let entity = match tag {
                    1 => {
                        self.take(8)?;
                        let p = self.point()?;
                        let scale = self.point()?;
                        let (s, c) = self.number()?.sin_cos();
                        let transform = Affine2D {
                            a: c * scale.x,
                            b: s * scale.x,
                            c: -s * scale.y,
                            d: c * scale.y,
                            e: p.x,
                            f: p.y,
                        };
                        Entity::Insert(self.string(255)?, transform)
                    }
                    2 => {
                        let line = Entity::Line(self.point()?, self.point()?);
                        self.rule()?;
                        line
                    }
                    3 => {
                        let p1 = self.point()?;
                        let p2 = self.point()?;
                        let center = self.point()?;
                        let radius = self.number()?.abs();
                        let start = self.number()?;
                        let sweep = self.number()?;
                        let at = |a: f64| center + Vec2::new(a.cos(), a.sin()) * radius;
                        if sweep.abs() > TAU + 1e-6
                            || at(start).dist(p1) > 0.001
                            || at(start + sweep).dist(p2) > 0.001
                        {
                            return Err(format!("Arco incoherente en «{name}» (0x{offset:x})."));
                        }
                        self.rule()?;
                        Entity::Arc {
                            center,
                            radius,
                            start,
                            sweep,
                        }
                    }
                    4 => {
                        self.take(8)?;
                        let center = self.point()?;
                        let radius = self.number()?.abs();
                        self.take(8)?;
                        self.rule()?;
                        Entity::Arc {
                            center,
                            radius,
                            start: 0.,
                            sweep: TAU,
                        }
                    }
                    9 | 11 => {
                        self.take(8)?;
                        let pos = self.point()?;
                        let leader = if tag == 11 {
                            let ends = (self.point()?, self.point()?);
                            self.take(42)?;
                            Some(ends)
                        } else {
                            None
                        };
                        let height = self.number()?.abs();
                        self.take(8)?; // El editor utiliza texto horizontal.
                        self.font()?;
                        Entity::Text {
                            pos,
                            height,
                            text: self.string(65535)?,
                            leader,
                        }
                    }
                    _ => {
                        return Err(format!(
                            "Entidad {tag} no admitida en «{name}» (0x{offset:x})."
                        ))
                    }
                };
                if flags & 0x0100 == 0 {
                    entities.push((code, entity));
                } else {
                    self.construction += 1;
                }
            }
            self.byte()?;
            if !entities.is_empty() {
                layers.push(Layer { name, entities });
            }
        }
    }
}
