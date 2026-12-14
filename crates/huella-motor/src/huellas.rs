//! Hash de palabras y shingles, y winnowing.

use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};

use xxhash_rust::xxh3::xxh3_64;

/// Hash de una palabra normalizada.
pub(crate) fn hash_palabra(palabra: &str) -> u64 {
    xxh3_64(palabra.as_bytes())
}

/// Hash de cada secuencia de `k` palabras. Hay `palabras.len() - k + 1` shingles, o
/// ninguno si el texto es más corto que `k`.
pub(crate) fn shingles(palabras: &[u64], k: usize) -> Vec<u64> {
    if k == 0 || palabras.len() < k {
        return Vec::new();
    }
    let mut buf = Vec::with_capacity(k * 8);
    palabras
        .windows(k)
        .map(|ventana| {
            buf.clear();
            for h in ventana {
                buf.extend_from_slice(&h.to_le_bytes());
            }
            xxh3_64(&buf)
        })
        .collect()
}

/// Winnowing robusto: en cada ventana de `w` hashes se elige el mínimo (el de más a la
/// derecha si hay empate) y se guarda una vez su posición. Si hay menos de `w` hashes se
/// elige el mínimo de todos.
pub(crate) fn winnowing(hashes: &[u64], w: usize) -> Vec<usize> {
    if hashes.is_empty() {
        return Vec::new();
    }
    let w = w.clamp(1, hashes.len());
    let mut elegidos = Vec::new();
    let mut ultimo: Option<usize> = None;
    for inicio in 0..=hashes.len() - w {
        let mut minimo = inicio;
        for i in inicio..inicio + w {
            if hashes[i] <= hashes[minimo] {
                minimo = i;
            }
        }
        if ultimo != Some(minimo) {
            elegidos.push(minimo);
            ultimo = Some(minimo);
        }
    }
    elegidos
}

/// Hasher que deja pasar una clave que ya es un hash de 64 bits.
#[derive(Debug, Default, Clone, Copy)]
pub(crate) struct HashDirecto(u64);

impl Hasher for HashDirecto {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 = self.0.rotate_left(8) ^ u64::from(b);
        }
    }

    fn write_u64(&mut self, n: u64) {
        self.0 = n;
    }
}

/// Mapa con claves que ya son hashes.
pub(crate) type MapaHash<V> = HashMap<u64, V, BuildHasherDefault<HashDirecto>>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shingles_por_ventana() {
        let p = [1, 2, 3, 4, 5, 6];
        assert_eq!(shingles(&p, 5).len(), 2);
        assert_eq!(shingles(&p, 7), Vec::<u64>::new());
        assert_eq!(
            shingles(&[1, 2, 3, 4, 5], 5),
            shingles(&[9, 1, 2, 3, 4, 5], 5)[1..]
        );
    }

    #[test]
    fn winnowing_elige_minimos_sin_repetir() {
        let h = [77, 72, 42, 17, 98, 50, 17, 98, 8, 88, 67, 39, 23, 17];
        // Ventanas de 4: el mínimo de más a la derecha de cada una.
        assert_eq!(winnowing(&h, 4), [3, 6, 8, 12, 13]);
        assert_eq!(winnowing(&[5, 3], 4), [1]);
        assert_eq!(winnowing(&[], 4), Vec::<usize>::new());
    }

    #[test]
    fn toda_ventana_tiene_una_huella() {
        let h: Vec<u64> = (0..500u64)
            .map(|i| i.wrapping_mul(0x9E37_79B9_7F4A_7C15))
            .collect();
        let elegidos = winnowing(&h, 4);
        for inicio in 0..=h.len() - 4 {
            assert!(elegidos.iter().any(|&e| (inicio..inicio + 4).contains(&e)));
        }
    }
}
