//! Utilidades de bits, paridades y CRC portadas del cliente RRG
//! (`common/lfdemod.c`, `client/src/util.c`, `common/crc.c`, `common/crc16.c`,
//! commit da509461b734a61994f8e430e3151e9084bf9718). Un "bit array" es un
//! `Vec<u8>` con un 0/1 por elemento, como en el cliente.

/// `num_to_bytebits`: `len` bits de `n`, el más significativo primero.
pub fn num_bits(n: u64, len: usize) -> Vec<u8> {
    (0..len).map(|i| ((n >> (len - 1 - i)) & 1) as u8).collect()
}

/// `num_to_bytebitsLSBF`: el menos significativo primero.
pub fn num_bits_lsbf(n: u64, len: usize) -> Vec<u8> {
    (0..len).map(|i| ((n >> i) & 1) as u8).collect()
}

/// Copia `src` en `dst[at..]`.
pub fn put(dst: &mut [u8], at: usize, src: &[u8]) {
    dst[at..at + src.len()].copy_from_slice(src);
}

/// `bytebits_to_byte`: bits (MSB primero) → número.
pub fn to_num(b: &[u8]) -> u64 {
    b.iter().fold(0u64, |a, x| (a << 1) | (*x as u64 & 1))
}

/// `bytebits_to_byteLSBF`.
pub fn to_num_lsbf(b: &[u8]) -> u64 {
    b.iter().rev().fold(0u64, |a, x| (a << 1) | (*x as u64 & 1))
}

/// Bits → bytes (rellena con ceros a la derecha si no es múltiplo de 8).
pub fn to_bytes(b: &[u8]) -> Vec<u8> {
    b.chunks(8).map(|c| (to_num(c) << (8 - c.len())) as u8).collect()
}

pub fn from_bytes(bytes: &[u8]) -> Vec<u8> {
    bytes.iter().flat_map(|b| num_bits(*b as u64, 8)).collect()
}

/// Hex en mayúsculas sin separadores.
pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02X}")).collect()
}

/// Hex (con o sin espacios) → bytes. Número impar de dígitos = error.
pub fn parse_hex(s: &str) -> Option<Vec<u8>> {
    let s: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    if s.is_empty() || !s.len().is_multiple_of(2) || !s.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok()).collect()
}

pub fn ones(b: &[u8]) -> usize {
    b.iter().filter(|x| **x & 1 == 1).count()
}

/// Bit de paridad par (hace par el total).
pub fn even_bit(b: &[u8]) -> u8 {
    (ones(b) % 2) as u8
}

/// Bit de paridad impar (hace impar el total).
pub fn odd_bit(b: &[u8]) -> u8 {
    1 - even_bit(b)
}

/// `wiegand_add_parity`: par sobre la primera mitad, datos, impar sobre la segunda.
pub fn wiegand_add_parity(src: &[u8]) -> Vec<u8> {
    let h = src.len() / 2;
    let mut v = vec![even_bit(&src[..h])];
    v.extend_from_slice(src);
    v.push(odd_bit(&src[h..h + h]));
    v
}

/// `addParity`: cada `p_len - 1` bits de datos añade un bit (1 impar, 0 par,
/// 2 siempre 1, 3 siempre 0). Lee ceros más allá del final, como el cliente
/// (que lee de un búfer mayor ya a cero).
pub fn add_parity(src: &[u8], src_len: usize, p_len: usize, p_type: u8) -> Vec<u8> {
    let get = |i: usize| src.get(i).copied().unwrap_or(0);
    let mut out = Vec::new();
    let mut word = 0;
    while word < src_len {
        let mut cnt = 0;
        for bit in 0..p_len - 1 {
            let v = get(word + bit);
            cnt += v as usize;
            out.push(v);
        }
        out.push(match p_type {
            3 => 0,
            2 => 1,
            t => ((cnt % 2) as u8 == t) as u8 ^ 1,
        });
        word += p_len - 1;
    }
    out
}

/// `removeParity`: quita el bit de paridad de cada grupo de `p_len`. `None`
/// si alguna paridad falla.
pub fn remove_parity(bits: &[u8], p_len: usize, p_type: u8) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    for chunk in bits.chunks(p_len) {
        if chunk.len() < p_len {
            out.extend_from_slice(chunk);
            break;
        }
        let (data, p) = chunk.split_at(p_len - 1);
        let ok = match p_type {
            3 => p[0] == 0,
            2 => p[0] == 1,
            t => ((ones(data) % 2) as u8 == t) as u8 ^ 1 == p[0],
        };
        if !ok {
            return None;
        }
        out.extend_from_slice(data);
    }
    Some(out)
}

pub fn reflect8(b: u8) -> u8 {
    b.reverse_bits()
}

/// CRC-8 genérico MSB primero.
fn crc8(data: &[u8], poly: u8, init: u8) -> u8 {
    let mut c = init;
    for b in data {
        c ^= b;
        for _ in 0..8 {
            c = if c & 0x80 != 0 { (c << 1) ^ poly } else { c << 1 };
        }
    }
    c
}

/// `CRC8Maxim` (poly 0x31 reflejado, init 0).
pub fn crc8_maxim(data: &[u8]) -> u8 {
    let mut c = 0u8;
    for b in data {
        c ^= b;
        for _ in 0..8 {
            c = if c & 1 != 0 { (c >> 1) ^ 0x8C } else { c >> 1 };
        }
    }
    c
}

/// `CRC8Cardx` (poly 0x07, init 0x2C), Gallagher.
pub fn crc8_cardx(data: &[u8]) -> u8 {
    crc8(data, 0x07, 0x2C)
}

/// CRC-16 CCITT MSB primero (poly 0x1021).
pub fn crc16_ccitt(data: &[u8], init: u16) -> u16 {
    let mut c = init;
    for b in data {
        c ^= (*b as u16) << 8;
        for _ in 0..8 {
            c = if c & 0x8000 != 0 { (c << 1) ^ 0x1021 } else { c << 1 };
        }
    }
    c
}

/// `crc16_fdxb`: CCITT sin reflejar la entrada, salida reflejada.
pub fn crc16_fdxb(data: &[u8]) -> u16 {
    crc16_ccitt(data, 0).reverse_bits()
}

/// `manchesterEncode2Bytes`: 1 → "10", 0 → "01".
pub fn manchester2(d: u16) -> u32 {
    (0..16).fold(0u32, |o, i| {
        let b = ((d >> (15 - i)) & 1) as u32;
        o | (1 << ((15 - i) * 2 + b))
    })
}

/// `DEC2BCD`.
pub fn dec2bcd(mut v: u64) -> u64 {
    let mut out = 0;
    let mut shift = 0;
    while v > 0 {
        out |= (v % 10) << shift;
        v /= 10;
        shift += 4;
    }
    out
}

/// Inversa de `DEC2BCD` (`None` si hay un nibble > 9).
pub fn bcd2dec(mut v: u64) -> Option<u64> {
    let mut out = 0;
    let mut mul = 1;
    while v > 0 {
        let d = v & 0xF;
        if d > 9 {
            return None;
        }
        out += d * mul;
        mul *= 10;
        v >>= 4;
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn helpers() {
        assert_eq!(num_bits(5, 4), vec![0, 1, 0, 1]);
        assert_eq!(num_bits_lsbf(5, 4), vec![1, 0, 1, 0]);
        assert_eq!(to_num(&[1, 0, 1]), 5);
        assert_eq!(to_bytes(&[1, 0, 1]), vec![0xA0]);
        assert_eq!(parse_hex("0a 1B"), Some(vec![0x0A, 0x1B]));
        assert_eq!(parse_hex("0a1"), None);
        // Paridad AWID: 3 bits + impar.
        assert_eq!(add_parity(&[0, 0, 0, 1, 1, 1], 6, 4, 1), vec![0, 0, 0, 1, 1, 1, 1, 0]);
        assert_eq!(remove_parity(&[0, 0, 0, 1, 1, 1, 1, 0], 4, 1), Some(vec![0, 0, 0, 1, 1, 1]));
        assert_eq!(remove_parity(&[0, 0, 0, 0], 4, 1), None);
        // Vectores estándar.
        assert_eq!(crc8_maxim(b"123456789"), 0xA1);
        assert_eq!(crc16_ccitt(b"123456789", 0), 0x31C3); // XMODEM
        assert_eq!(manchester2(0x0001), 0x5555_5556);
        assert_eq!(dec2bcd(112233), 0x112233);
        assert_eq!(bcd2dec(0x2000), Some(2000));
        assert_eq!(bcd2dec(0x1A), None);
    }
}
