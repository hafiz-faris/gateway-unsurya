

pub fn extract_nim_candidate(message: &str) -> Option<String> {
    for token in message.split(|c: char| !c.is_ascii_alphanumeric()) {
        if token.len() >= 8 && token.chars().all(|c| c.is_ascii_digit()) {
            return Some(token.to_string());
        }
    }
    None
}


pub async fn find_mahasiswa_by_nim(
    pool: &Pool,

pub async fn query_keuangan_mysql(pool: &Pool, nim: &str) -> Result<String, String> {
    let mut conn = tokio::time::timeout(Duration::from_secs(5), pool.get_conn())
        .await
        .map_err(|_| "timeout koneksi MySQL".to_string())?
        .map_err(|e| format!("koneksi MySQL gagal: {e}"))?;

    let mhs: Option<(String, String, i32)> = conn
        .exec_first(
            "SELECT nama, prodi, semester FROM mahasiswa WHERE nim = :nim LIMIT 1",
            params! { "nim" => nim },
        )
        .await
        .map_err(|e| format!("query mahasiswa gagal: {e}"))?;

    let rows: Vec<(String, i64, String, String)> = conn
        .exec(
            "SELECT periode, nominal, status_bayar, DATE_FORMAT(jatuh_tempo, '%Y-%m-%d') FROM tagihan_ukt WHERE nim = :nim ORDER BY id DESC",
            params! { "nim" => nim },
        )
        .await
        .map_err(|e| format!("query tagihan_ukt gagal: {e}"))?;

    drop(conn);

    if rows.is_empty() {
        return Ok(format!("Belum ada catatan tagihan UKT untuk NIM {nim}."));
    }

    let mut total_all: i64 = 0;
    let mut belum_lunas_total: i64 = 0;
    let mut ada_belum_lunas = false;

    for (_, nominal, status_bayar, _) in &rows {
        total_all += *nominal;
        if !status_bayar.to_uppercase().contains("LUNAS")
            || status_bayar.to_uppercase().contains("BELUM")
        {
            ada_belum_lunas = true;
            belum_lunas_total += *nominal;
        }
    }

    let status_ringkasan = if !ada_belum_lunas {
        "Sudah lunas semua."
    } else {
        "Belum lunas."
    };

    let nama_label = match mhs {
        Some((nama, prodi, sem)) => format!("{nama} (NIM {nim}, {prodi} sem. {sem})"),
        None => format!("NIM {nim}"),
    };

    let mut reply = format!(
        "Tagihan UKT {nama_label} — {status_ringkasan}\nTotal keseluruhan: {}",
        format_rupiah(total_all)
    );

    if ada_belum_lunas {
        reply.push_str(&format!(
            "\nSisa yang belum lunas: {}",
            format_rupiah(belum_lunas_total)
        ));
    }

    for (periode, nominal, status_bayar, jatuh_tempo) in rows {
        reply.push_str(&format!(
            "\n• {periode}: {} ({status_bayar}, jatuh tempo {jatuh_tempo})",
            format_rupiah(nominal)
        ));
    }

    Ok(reply)
}


pub async fn query_akademik_mysql(pool: &Pool, nim: &str, message: &str) -> Result<String, String> {
    let lower = message.to_lowercase();
    let filter_jenis = if lower.contains("krs") {
        Some("KRS")
    } else if lower.contains("nilai") {
        Some("NILAI")
    } else if lower.contains("jadwal") || lower.contains("kuliah") {
        Some("JADWAL")
    } else {
        None
    };

    let mut conn = tokio::time::timeout(Duration::from_secs(5), pool.get_conn())
        .await
        .map_err(|_| "timeout koneksi MySQL".to_string())?
        .map_err(|e| format!("koneksi MySQL gagal: {e}"))?;

    let mhs: Option<(String, String, i32)> = conn
        .exec_first(
            "SELECT nama, prodi, semester FROM mahasiswa WHERE nim = :nim LIMIT 1",
            params! { "nim" => nim },
        )
        .await
        .map_err(|e| format!("query mahasiswa gagal: {e}"))?;

    let rows: Vec<(String, String, String, String)> = if let Some(jenis) = filter_jenis {
        conn.exec(
            "SELECT jenis, kode_mk, mata_kuliah, info_detail FROM jadwal_akademik WHERE nim = :nim AND jenis = :jenis ORDER BY id ASC",
            params! { "nim" => nim, "jenis" => jenis },
        )
        .await
        .map_err(|e| format!("query jadwal_akademik gagal: {e}"))?
    } else {
        conn.exec(
            "SELECT jenis, kode_mk, mata_kuliah, info_detail FROM jadwal_akademik WHERE nim = :nim ORDER BY id ASC",
            params! { "nim" => nim },
        )
        .await
        .map_err(|e| format!("query jadwal_akademik gagal: {e}"))?
    };

    drop(conn);

    if rows.is_empty() {
        return Ok(format!("Belum ada data akademik untuk NIM {nim}."));
    }

    let nama_label = match mhs {
        Some((nama, prodi, sem)) => format!("{nama} (NIM {nim}, {prodi} sem. {sem})"),
        None => format!("NIM {nim}"),
    };

    let mut reply = format!("Info akademik {nama_label}:");
    for (jenis, kode_mk, mata_kuliah, info_detail) in rows {
        reply.push_str(&format!(
            "\n• [{jenis}] {kode_mk} {mata_kuliah} — {info_detail}"
        ));
    }

    Ok(reply)
}

