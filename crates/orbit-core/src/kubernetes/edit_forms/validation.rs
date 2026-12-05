

pub(super) fn resolve_storage_multiplier(raw_suffix: &str) -> Option<f64> {
    if raw_suffix.is_empty() {
        return Some(1.0);
    }
    if raw_suffix == "m" {
        return Some(1e-3);
    }

    match raw_suffix.to_ascii_lowercase().as_str() {
        "ki" | "kib" => return Some(1024_f64),
        "mi" | "mib" => return Some(1024_f64.powi(2)),
        "gi" | "gib" => return Some(1024_f64.powi(3)),
        "ti" | "tib" => return Some(1024_f64.powi(4)),
        "pi" | "pib" => return Some(1024_f64.powi(5)),
        "ei" | "eib" => return Some(1024_f64.powi(6)),
        _ => {}
    }

    match raw_suffix {
        "k" | "K" | "kB" | "KB" | "kb" => Some(1e3),
        "M" | "MB" | "mb" => Some(1e6),
        "G" | "GB" | "gb" => Some(1e9),
        "T" | "TB" | "tb" => Some(1e12),
        "P" | "PB" | "pb" => Some(1e15),
        "E" | "EB" | "eb" => Some(1e18),
        _ => None,
    }
}

pub(super) fn split_storage_quantity(trimmed: &str) -> Option<(&str, &str)> {
    let bytes = trimmed.as_bytes();
    if bytes.is_empty() {
        return None;
    }

    let mut idx = 0;
    if bytes[idx] == b'+' || bytes[idx] == b'-' {
        idx += 1;
    }

    let num_start = idx;
    let mut has_digits = false;
    while idx < bytes.len() && bytes[idx].is_ascii_digit() {
        has_digits = true;
        idx += 1;
    }
    if idx < bytes.len() && bytes[idx] == b'.' {
        idx += 1;
        while idx < bytes.len() && bytes[idx].is_ascii_digit() {
            has_digits = true;
            idx += 1;
        }
    }
    if !has_digits || idx == num_start {
        return None;
    }

    // Optional scientific notation exponent (e.g. 1e9, 2.5E+3)
    if idx < bytes.len() && (bytes[idx] == b'e' || bytes[idx] == b'E') {
        let exp_marker = idx;
        idx += 1;
        if idx < bytes.len() && (bytes[idx] == b'+' || bytes[idx] == b'-') {
            idx += 1;
        }
        let exp_digits_start = idx;
        while idx < bytes.len() && bytes[idx].is_ascii_digit() {
            idx += 1;
        }
        if idx == exp_digits_start {
            // Not an exponent; rewind so 'E'/'Ei' is treated as a unit suffix.
            idx = exp_marker;
        }
    }

    let num_part = &trimmed[..idx];
    let rest = trimmed[idx..].trim_start();
    if !rest.bytes().all(|b| b.is_ascii_alphabetic()) {
        return None;
    }

    Some((num_part, rest))
}

pub fn parse_storage_bytes(value: &str) -> f64 {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed == "-" {
        return 0.0;
    }
    let Some((num_str, suffix)) = split_storage_quantity(trimmed) else {
        return 0.0;
    };
    let Ok(num) = num_str.parse::<f64>() else {
        return 0.0;
    };
    if !num.is_finite() || num <= 0.0 {
        return 0.0;
    }
    let Some(multiplier) = resolve_storage_multiplier(suffix) else {
        return 0.0;
    };
    let result = num * multiplier;
    if result.is_finite() && result > 0.0 {
        result
    } else {
        0.0
    }
}

pub fn is_valid_storage_quantity(value: &str) -> bool {
    parse_storage_bytes(value) > 0.0
}

pub fn validate_pvc_storage_expansion(initial_quantity: &str, new_quantity: &str) -> bool {
    let initial_bytes = parse_storage_bytes(initial_quantity);
    let new_bytes = parse_storage_bytes(new_quantity);
    if new_bytes <= 0.0 {
        return false;
    }
    new_bytes >= initial_bytes
}

pub(super) fn is_valid_rfc1123_segment(segment: &str) -> bool {
    if segment.is_empty() {
        return false;
    }
    let bytes = segment.as_bytes();
    let is_alnum = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit();
    if !is_alnum(bytes[0]) || !is_alnum(bytes[bytes.len() - 1]) {
        return false;
    }
    bytes.iter().all(|&b| is_alnum(b) || b == b'-')
}

pub fn is_valid_k8s_name(name: &str) -> bool {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.len() > 253 {
        return false;
    }
    trimmed.split('.').all(is_valid_rfc1123_segment)
}

pub fn is_valid_k8s_label(name: &str) -> bool {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.len() > 63 {
        return false;
    }
    is_valid_rfc1123_segment(trimmed)
}

pub fn is_valid_host(host: &str) -> bool {
    let trimmed = host.trim();
    if trimmed.is_empty() || trimmed.len() > 253 {
        return false;
    }
    let remainder = trimmed.strip_prefix("*.").unwrap_or(trimmed);
    if remainder.is_empty() || remainder.contains('*') {
        return false;
    }
    remainder
        .split('.')
        .all(|seg| !seg.is_empty() && seg.len() <= 63 && is_valid_rfc1123_segment(seg))
}

pub fn is_valid_path(path: &str) -> bool {
    let trimmed = path.trim();
    trimmed.is_empty() || trimmed.starts_with('/')
}

pub fn is_valid_port(port: &str) -> bool {
    let trimmed = port.trim();
    trimmed.parse::<u16>().is_ok_and(|p| p >= 1)
}

pub fn is_valid_cron(schedule: &str) -> bool {
    let trimmed = schedule.trim();
    if trimmed.is_empty() {
        return false;
    }
    const MACROS: &[&str] = &[
        "@yearly",
        "@annually",
        "@monthly",
        "@weekly",
        "@daily",
        "@midnight",
        "@hourly",
    ];
    if MACROS.contains(&trimmed) {
        return true;
    }
    let parts: Vec<&str> = trimmed.split_whitespace().collect();
    if parts.len() != 5 {
        return false;
    }
    parts.iter().all(|part| {
        !part.is_empty()
            && part
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'*' | b',' | b'-' | b'/'))
    })
}

pub(super) fn is_valid_int_or_percent(value: &str) -> bool {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return true;
    }
    if let Some(pct_str) = trimmed.strip_suffix('%') {
        return !pct_str.is_empty()
            && pct_str.bytes().all(|b| b.is_ascii_digit())
            && pct_str.parse::<u32>().is_ok_and(|pct| pct <= 100);
    }
    trimmed.bytes().all(|b| b.is_ascii_digit()) && trimmed.parse::<u32>().is_ok()
}

pub fn is_valid_max_unavailable(value: &str) -> bool {
    is_valid_int_or_percent(value)
}

pub fn is_valid_max_surge(value: &str) -> bool {
    is_valid_int_or_percent(value)
}
