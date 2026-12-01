//! Ядро патчера: поиск игры, PE-парсинг, патч/откат, миграция сейвов.
//! Независимо от GUI — можно использовать и из консольной версии.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

pub const CSIDL_PERSONAL: u8 = 0x05;
pub const CSIDL_APPDATA: u8 = 0x1A;
pub const CSIDL_COMMON_APPDATA: u8 = 0x23;
pub const BACKUP_SUFFIX: &str = "hlm-rus-fixer.bak";

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum State {
    Original,
    Patched,
    Unknown,
}

/// True, если в пути только ASCII (движок игры ломается о не-ASCII символы).
fn is_ascii_path(s: &str) -> bool {
    s.is_ascii()
}

/// Куда патчить: %APPDATA%, если он латинский; иначе %PROGRAMDATA%
/// (случай русского имени пользователя Windows).
pub fn target_csidl() -> u8 {
    match env::var("APPDATA") {
        Ok(p) if is_ascii_path(&p) => CSIDL_APPDATA,
        _ => CSIDL_COMMON_APPDATA,
    }
}

/// Папка, куда игра будет складывать конфиг/сейвы после патча.
pub fn save_dir_for(csidl: u8) -> Option<PathBuf> {
    let base = match csidl {
        CSIDL_APPDATA => env::var("APPDATA").ok()?,
        CSIDL_COMMON_APPDATA => env::var("PROGRAMDATA").ok()?,
        _ => return None,
    };
    Some(Path::new(&base).join(r"My Games\HotlineMiami"))
}

fn describe_csidl(csidl: u8) -> &'static str {
    match csidl {
        CSIDL_APPDATA => "%APPDATA%",
        CSIDL_COMMON_APPDATA => "%PROGRAMDATA%",
        _ => "%UNKNOWN%",
    }
}

/// Состояние конкретной копии игры.
pub fn game_state(exe: &Path) -> State {
    let data = match fs::read(exe) {
        Ok(d) => d,
        Err(_) => return State::Unknown,
    };
    let sites = match find_csidl_sites(&data) {
        Ok(s) if !s.is_empty() => s,
        _ => return State::Unknown,
    };
    match data[sites[0]] {
        CSIDL_PERSONAL => State::Original,
        CSIDL_APPDATA | CSIDL_COMMON_APPDATA => State::Patched,
        _ => State::Unknown,
    }
}

/// Установить аргумент CSIDL в вызове SHGetFolderPathA.
/// `target == CSIDL_APPDATA` — патч, `CSIDL_PERSONAL` — откат.
pub fn set_csidl(exe: &Path, target: u8) -> Result<String, String> {
    let mut data = fs::read(exe).map_err(|e| friendly_io(&e))?;
    let sites = find_csidl_sites(&data)?;
    if sites.is_empty() {
        return Err("вызов SHGetFolderPathA не найден (другая версия игры?)".into());
    }

    let current = data[sites[0]];
    if current == target {
        return Ok("уже пропатчено".into());
    }
    if current != CSIDL_PERSONAL && current != CSIDL_APPDATA && current != CSIDL_COMMON_APPDATA {
        return Err(format!("неожиданный байт 0x{current:02X}, не трогаю"));
    }

    // Бэкап рядом с exe (один раз, не затирая существующий).
    let bak = exe.with_extension(BACKUP_SUFFIX);
    if !bak.exists() {
        fs::write(&bak, &data).map_err(|e| friendly_io(&e))?;
    }

    for &off in &sites {
        data[off] = target;
    }
    fs::write(exe, &data).map_err(|e| friendly_io(&e))?;
    Ok(if target == CSIDL_PERSONAL {
        "восстановлено".into()
    } else {
        format!("пропатчено -> {}", describe_csidl(target))
    })
}

fn friendly_io(e: &std::io::Error) -> String {
    if e.kind() == std::io::ErrorKind::PermissionDenied {
        "нет прав на запись (нужен запуск от администратора)".into()
    } else {
        e.to_string()
    }
}

// ------------------------- PE parsing -------------------------

struct Pe {
    sections: Vec<(u32, u32, u32)>, // (virtual_address, virtual_size, raw_offset)
    import_dir_rva: u32,
    image_base: u32,
}

impl Pe {
    fn rva_to_off(&self, rva: u32) -> Option<usize> {
        for &(vaddr, vsize, roff) in &self.sections {
            if rva >= vaddr && rva < vaddr + vsize {
                return Some((roff + (rva - vaddr)) as usize);
            }
        }
        None
    }
}

fn parse_pe(data: &[u8]) -> Result<Pe, String> {
    let rd_u16 = |o: usize| -> Result<u16, String> {
        data.get(o..o + 2)
            .map(|b| u16::from_le_bytes([b[0], b[1]]))
            .ok_or_else(|| "файл обрезан".to_string())
    };
    let rd_u32 = |o: usize| -> Result<u32, String> {
        data.get(o..o + 4)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
            .ok_or_else(|| "файл обрезан".to_string())
    };

    let pe_off = rd_u32(0x3C)? as usize;
    if data.get(pe_off..pe_off + 4) != Some(b"PE\0\0") {
        return Err("это не PE-файл".into());
    }
    let coff = pe_off + 4;
    let num_sections = rd_u16(coff + 2)? as usize;
    let opt_size = rd_u16(coff + 16)? as usize;
    let opt = coff + 20;
    if rd_u16(opt)? != 0x10B {
        return Err("ожидался PE32 (32-битный exe)".into());
    }
    let image_base = rd_u32(opt + 28)?;
    let import_dir_rva = rd_u32(opt + 96 + 8)?; // DataDirectory[1] = Import Table

    let sec_off = opt + opt_size;
    let mut sections = Vec::new();
    for i in 0..num_sections {
        let o = sec_off + i * 40;
        let vsize = rd_u32(o + 8)?;
        let vaddr = rd_u32(o + 12)?;
        let rsize = rd_u32(o + 16)?;
        let roff = rd_u32(o + 20)?;
        sections.push((vaddr, vsize.max(rsize), roff));
    }
    Ok(Pe {
        sections,
        import_dir_rva,
        image_base,
    })
}

/// Находит оффсеты байта-аргумента CSIDL в вызовах SHGetFolderPathA:
/// `6A 05` (push CSIDL_PERSONAL) перед `FF 15 <iat>`.
fn find_csidl_sites(data: &[u8]) -> Result<Vec<usize>, String> {
    let pe = parse_pe(data)?;
    let rd_u32 = |o: usize| -> Option<u32> {
        data.get(o..o + 4)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    };

    // Идём по Import Directory, ищем IAT-слот SHGetFolderPathA.
    let mut imp_off = pe
        .rva_to_off(pe.import_dir_rva)
        .ok_or("битая таблица импортов")?;
    let mut iat_slot_va: Option<u32> = None;
    loop {
        let oft = rd_u32(imp_off).ok_or("битая таблица импортов")?;
        let ft = rd_u32(imp_off + 16).ok_or("битая таблица импортов")?;
        if oft == 0 && ft == 0 {
            break;
        }
        let ilt_rva = if oft != 0 { oft } else { ft };
        let mut o = pe.rva_to_off(ilt_rva).ok_or("битый ILT")?;
        let mut j: u32 = 0;
        loop {
            let entry = rd_u32(o).ok_or("битый ILT")?;
            if entry == 0 {
                break;
            }
            if entry & 0x8000_0000 == 0 {
                let hn = pe.rva_to_off(entry).ok_or("битый hint/name")?;
                if data.get(hn + 2..hn + 2 + 16) == Some(b"SHGetFolderPathA") {
                    iat_slot_va = Some(pe.image_base + ft + j * 4);
                }
            }
            o += 4;
            j += 1;
        }
        imp_off += 20;
    }
    let iat_va = iat_slot_va.ok_or("SHGetFolderPathA не импортируется")?;

    // Ищем call dword ptr [iat_va]:  FF 15 <va>
    let mut needle = vec![0xFF, 0x15];
    needle.extend_from_slice(&iat_va.to_le_bytes());
    let mut sites = Vec::new();
    let mut pos = 0;
    while let Some(idx) = find_subslice(&data[pos..], &needle) {
        let call = pos + idx;
        // Сканируем до 12 байт назад в поисках `6A 05` / `6A 1A`
        // (push CSIDL_PERSONAL или уже пропатченный push CSIDL_APPDATA).
        let back = call.saturating_sub(12);
        for k in back..call {
            if data[k] == 0x6A
                && (data[k + 1] == CSIDL_PERSONAL
                    || data[k + 1] == CSIDL_APPDATA
                    || data[k + 1] == CSIDL_COMMON_APPDATA)
            {
                sites.push(k + 1);
            }
        }
        pos = call + 1;
    }
    Ok(sites)
}

fn find_subslice(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

// ------------------------- Поиск игры -------------------------

/// Все копии HotlineGL.exe во всех библиотеках Steam + рядом с патчером.
pub fn find_all_game_exes() -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = Vec::new();
    if let Some(steam) = reg_query(r"HKLM\SOFTWARE\WOW6432Node\Valve\Steam", "InstallPath")
        .or_else(|| reg_query(r"HKCU\Software\Valve\Steam", "SteamPath"))
    {
        let steamapps = Path::new(&steam).join("steamapps");
        roots.push(steamapps.clone());
        // Дополнительные библиотеки из libraryfolders.vdf
        let vdf = steamapps.join("libraryfolders.vdf");
        if let Ok(text) = fs::read_to_string(&vdf) {
            for line in text.lines() {
                let t = line.trim();
                if t.starts_with("\"path\"") {
                    if let Some(p) = t.split('"').nth(3) {
                        roots.push(PathBuf::from(p.replace("\\\\", "\\")).join("steamapps"));
                    }
                }
            }
        }
    }

    let mut found: Vec<PathBuf> = Vec::new();
    for root in roots {
        let exe = root.join(r"common\hotline_miami\HotlineGL.exe");
        if exe.is_file() && !found.contains(&exe) {
            found.push(exe);
        }
    }
    // Патчер лежит рядом с игрой?
    if let Ok(me) = env::current_exe() {
        if let Some(dir) = me.parent() {
            let exe = dir.join("HotlineGL.exe");
            if exe.is_file() && !found.contains(&exe) {
                found.push(exe);
            }
        }
    }
    found
}

fn reg_query(key: &str, value: &str) -> Option<String> {
    let out = Command::new("reg")
        .args(["query", key, "/v", value])
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let line = text.lines().find(|l| l.contains(value))?;
    // Формат: "    <имя>    <REG_тип>    <значение>" — тип бывает REG_SZ, REG_EXPAND_SZ и т.д.
    let pos = line.find("REG_")?;
    let rest = &line[pos..];
    let val_start = rest.find(char::is_whitespace)?;
    Some(rest[val_start..].trim().to_string())
}

// ------------------------- Миграция сейвов -------------------------

pub fn migrate_saves(target: u8) -> Result<String, String> {
    let docs = reg_query(
        r"HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\User Shell Folders",
        "Personal",
    )
    .ok_or("не удалось узнать путь к «Документам»")?;
    let docs = docs.replace(
        "%USERPROFILE%",
        &env::var("USERPROFILE").unwrap_or_default(),
    );

    let src = Path::new(&docs).join(r"My Games\HotlineMiami");
    let dst = save_dir_for(target).ok_or("нет целевой папки")?;

    if !src.is_dir() {
        return Ok("Сейвов в «Документах» нет — переносить нечего.".into());
    }
    fs::create_dir_all(&dst).map_err(|e| e.to_string())?;
    let mut copied = 0;
    for entry in fs::read_dir(&src).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let from = entry.path();
        if from.is_file() {
            fs::copy(&from, dst.join(entry.file_name())).map_err(|e| e.to_string())?;
            copied += 1;
        }
    }
    Ok(format!(
        "Сейвы перенесены ({copied} файлов) в {}",
        dst.display()
    ))
}
