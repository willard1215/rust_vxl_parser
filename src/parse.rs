use std::collections::HashMap;
use std::fs::File;
use std::io::{self, BufRead, BufReader, Cursor, Error, ErrorKind, Read, Result, Seek, SeekFrom};
use std::path::Path;
use byteorder::{LittleEndian, ReadBytesExt};
use regex::Regex;

#[derive(Debug)]
enum SectionKind {
    GlobalData,
    Chunk,
    Entity,
    Water,
    Script,
    Treeview,
    Unknown(String),
}

impl SectionKind {
    fn from_header(h: &str) -> Self {
        match h {
            "global_data" => Self::GlobalData,
            "chunk" => Self::Chunk,
            "entity" => Self::Entity,
            "water" => Self::Water,
            "script" => Self::Script,
            "treeview" => Self::Treeview,
            other => Self::Unknown(other.to_owned()),
        }
    }
}

#[derive(Debug, Default, Clone)]
pub struct VoxelData {
    pub global_data: Option<GlobalData>,
    pub chunk: Option<Chunk>,
    pub entity: Option<Entity>,
    pub water: Option<Water>,
    pub script: Option<Script>,
    pub treeview: Option<Treeview>,
    pub extras: HashMap<String, Vec<u8>>,
}

#[derive(Debug, Default, Clone)]
pub struct GlobalData {
    pub version: String,
    pub skyname: String,
    pub fog_color: Vec<u8>,
    pub day_light: Vec<u8>,
    pub inv_light: Vec<u8>,
    pub gamemode: Vec<u8>,
    pub playtime: Vec<u8>,
    pub respawn: Vec<u8>,
    pub weather: Vec<u8>,
    pub maxplayernum: Vec<u8>,
    pub fog_density: Vec<u8>,
    pub vis_dist: Vec<u8>,
    pub reset_trigger: Vec<u8>,
    pub friendly_fire: Vec<u8>,
    pub player_collision: Vec<u8>,
    pub enable_tps: Vec<u8>,
    pub minplayernum: Vec<u8>,
    pub end_rule: Vec<u8>,
    pub init_back: Vec<u8>,
    pub human_destroy: Vec<u8>,
    pub zombi_destroy: Vec<u8>,
    pub zombi_seethru: Vec<u8>,
    pub fog_on: Vec<u8>,
    pub respawntime: Vec<u8>,
    pub defeatbywipe: Vec<u8>,
    pub enemyfire: Vec<u8>,
    pub seekerPenalty: Vec<u8>,
    pub hiderproplimit: Vec<u8>,
    pub maxplaydate: Vec<u8>,
    pub maxlevel: Vec<u8>,
    pub maxsheltertier: Vec<u8>,
    pub shelterlastdaywin: Vec<u8>,
    pub shelterbuildrange: Vec<u8>,
    pub shelterMonsterInfo: Vec<u8>,
    pub remove_dim_light: Vec<u8>,
    pub gdmknifekillbonus: Vec<u8>,
    pub gdmupperlvkillbonus: Vec<u8>,
    pub use_level: Vec<u8>,
    pub level_setting: Vec<u8>,
    pub use_diff: Vec<u8>,
    pub diff_setting: Vec<u8>,
}

#[derive(Debug, Default, Clone)]
pub struct Chunk{
    pub version: String,
    pub chunk: Vec<ChunkData>,
}

#[derive(Debug, Default, Clone)]
pub struct ChunkData {
    pub length: u32,
    pub magic: u32,
    pub x: u8,
    pub y: u8,
    pub z: u8,
    pub data_type: u8,
    pub data: Vec<u8>,
}

#[derive(Debug, Default, Clone)]
pub struct Entity {
    pub version: String,
    pub entity: Vec<EntityData>,
}

#[derive(Debug, Default, Clone)]
pub struct EntityData {
    pub magic: Vec<u8>,
}

#[derive(Debug, Default, Clone)]
pub struct Water {
    pub version: String,
    pub frontier_count: String,
}

#[derive(Debug, Default, Clone)]
pub struct Script {
    pub version: String,
    pub spec: Vec<u8>,
    // 스크립트 갯수
    pub game_size: Vec<u8>,
    // 스크립트 
    pub script: Vec<ScriptData>,
}

#[derive(Debug, Default, Clone)]
pub struct ScriptData {
    pub game_name: String,
    pub game_content: String,
}


#[derive(Debug, Default, Clone)]
pub struct Treeview {
    pub version: String,
    pub treeview: Vec<TreeviewData>,
}

#[derive(Debug, Clone)]
pub struct TreeviewData {
    pub data: Vec<u8>,
}

#[derive(Debug, Clone)]
pub struct Section {
    pub name: String,
    pub data: Vec<u8>,
}



////////////////////////////////////////////////////////////
////////////////////////////////////////////////////////////
////////////////////////////////////////////////////////////








fn bytes_to_hex(bytes: &[u8]) -> String {
    bytes.iter()
        .map(|b| format!("{:02X}", b))
        .collect::<Vec<String>>()
        .join(" ")
}

fn find_next_header<R: BufRead>(r: &mut R) -> io::Result<Option<SectionKind>> {
    let mut buf = Vec::<u8>::new();
    loop {
        buf.clear();
        if r.read_until(b'\n', &mut buf)? == 0 {
            return Ok(None);        // EOF
        }

        if buf.first() == Some(&b'[') {
            /* ----- 줄 끝 제어문자 제거 ----- */
            while matches!(buf.last(), Some(b'\n' | b'\r')) {
                buf.pop();
            }

            /* 이제 ASCII 검증 */
            if buf.iter().all(|&b| (0x20..=0x7E).contains(&b) || b == b'[' || b == b']') {
                let line   = String::from_utf8_lossy(&buf);
                let header = line.trim_matches(&['[', ']'][..]);
                //커서 위치
                return Ok(Some(SectionKind::from_header(header)));
            }
        }
        /* 헤더가 아니면—바이너리 안의 LF—계속 스킵 */
    }
}


/* ────────────────────────────────────────────────────────── */
/* 1.  키 이름을 읽고 구분자('=' 또는 ':')를 돌려주는 헬퍼       */
/* ────────────────────────────────────────────────────────── */
fn read_key_and_sep<R: BufRead>(r: &mut R) -> io::Result<Option<(String, u8)>> {
    // ①  CRLF·LF·빈줄 전부 건너뛰기
    loop {
        match r.fill_buf()?.first().copied() {
            None                 => return Ok(None), // EOF
            Some(b'\n' | b'\r')  => { r.consume(1); } // 공백줄·CR 제거
            _                    => break,
        }
    }

    // ②  키 스캔
    let mut key_bytes = Vec::new();
    loop {
        let mut b = [0u8; 1];
        r.read_exact(&mut b)?;
        match b[0] {
            b'=' | b':' => {
                let key = String::from_utf8_lossy(&key_bytes)
                    .trim_end_matches('\r')    // ← CR 제거
                    .to_owned();
                return Ok(Some((key, b[0])));
            }
            b'\n' => {         // 잘못된 빈줄 → 다시 ① 로
                return Ok(None);
            }
            byte => key_bytes.push(byte),
        }
    }
}

/* ────────────────────────────────────────────────────────── */
/* 2.  텍스트 값을 끝까지 읽어 String 으로 돌려주는 헬퍼         */
/*     (read_until(b'\n') 는 LF 를 포함하므로 trim 필요)        */
/* ────────────────────────────────────────────────────────── */
fn read_text_line<R: BufRead>(r: &mut R) -> io::Result<String> {
    let mut buf = Vec::<u8>::new();
    r.read_until(b'\n', &mut buf)?;
    Ok(String::from_utf8_lossy(&buf).trim().to_owned())
}

/* ────────────────────────────────────────────────────────── */
/* global_data  섹션 파서                                 */
/* ────────────────────────────────────────────────────────── */
pub fn parse_global_data<R: BufRead + Seek>(r: &mut R) -> io::Result<GlobalData> {
        

    let mut gd = GlobalData::default();

    /* 본문 반복 */
    loop {
        /* 다음 바이트로 섹션 종료 조건 검사 */
        match r.fill_buf()?.first().copied() {
            None | Some(b'[') => break,           // EOF or 다음 섹션
            _ => {}
        }

        /* ----  키 + 구분자 읽기 ---- */
        let (key, sep) = match read_key_and_sep(r)? {
            Some(v) => v,
            None    => break,
        };

        if sep == b'=' {
            /* ----  텍스트 값 ---- */
            let val = read_text_line(r)?;
            match key.as_str() {
                "version" => gd.version = val,
                "skyname" => gd.skyname = val,
                _ => { /* 필요하면 로그 */ }
            }
        } else {
            /* ----  바이너리 값 ---- */
            let len = r.read_u32::<LittleEndian>()? as usize;


            const MAX_BIN: usize = 16 * 1024 * 1024;          // 16 MB 상한
            if len > MAX_BIN {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("binary blob too large: {len} bytes"),
                ));
            }

            /* 실제 데이터 읽기 */
            let mut data = vec![0u8; len];
            r.read_exact(&mut data)?;

            /* 줄바꿈(LF 또는 CRLF) 소비 */
            let mut nl = [0u8; 1];
            if r.read_exact(&mut nl).is_ok() {
                if nl[0] == b'\r' {
                    r.read_exact(&mut nl)?;        // 기대하는 LF
                } else if nl[0] != b'\n' {
                    /* 예상치 못한 바이트 → 되돌려서 다음 루프에서 처리 */
                    r.seek(SeekFrom::Current(-1))?;
                }
            }

            /* 키별 매핑 */
            match key.as_str() {
                "fog_color"            => gd.fog_color            = data,
                "day_light"            => gd.day_light            = data,
                "inv_light"            => gd.inv_light            = data,
                "gamemode"             => gd.gamemode             = data,
                "playtime"             => gd.playtime             = data,
                "respawn"              => gd.respawn              = data,
                "weather"              => gd.weather              = data,
                "maxplayernum"         => gd.maxplayernum         = data,
                "fog_density.v2"       => gd.fog_density          = data,
                "vis_dist"             => gd.vis_dist             = data,
                "reset_trigger"        => gd.reset_trigger        = data,
                "friendly_fire"        => gd.friendly_fire        = data,
                "player_collision"     => gd.player_collision     = data,
                "enable_tps"           => gd.enable_tps           = data,
                "minplayernum"         => gd.minplayernum         = data,
                "end_rule"             => gd.end_rule             = data,
                "init_back"            => gd.init_back            = data,
                "human_destroy"        => gd.human_destroy        = data,
                "zombi_destroy"        => gd.zombi_destroy        = data,
                "zombi_seethru"        => gd.zombi_seethru        = data,
                "fog_on"               => gd.fog_on               = data,
                "respawntime"          => gd.respawntime          = data,
                "defeatbywipe"         => gd.defeatbywipe         = data,
                "enemyfire"            => gd.enemyfire            = data,
                "seekerPenalty"        => gd.seekerPenalty        = data,
                "hiderproplimit"       => gd.hiderproplimit       = data,
                "maxplaydate"          => gd.maxplaydate          = data,
                "maxlevel"             => gd.maxlevel             = data,
                "maxsheltertier"       => gd.maxsheltertier       = data,
                "shelterlastdaywin"    => gd.shelterlastdaywin    = data,
                "shelterbuildrange"    => gd.shelterbuildrange    = data,
                "shelterMonsterInfo"   => gd.shelterMonsterInfo   = data,
                "remove_dim_light"     => gd.remove_dim_light     = data,
                "gdmknifekillbonus"    => gd.gdmknifekillbonus    = data,
                "gdmupperlvkillbonus"  => gd.gdmupperlvkillbonus  = data,
                "use_level"            => gd.use_level            = data,
                "level_setting"        => gd.level_setting        = data,
                "use_diff"             => gd.use_diff             = data,
                "diff_setting"         => gd.diff_setting         = data,
                _ => { /* 모르는 키는 무시하거나 extras에 저장 */ }
            }
        }
    }
    // println!("gd: {:?}", gd);
    Ok(gd)
}

fn parse_chunk_detail<R: BufRead + Seek>(r: &mut R) -> io::Result<Vec<ChunkData>> {
    let MAX_CHUNK_SIZE = 6912;

    //커서 1칸 앞으로 이동
    r.seek(SeekFrom::Current(-1))?;

    let mut chunks = Vec::with_capacity(MAX_CHUNK_SIZE);


    while chunks.len() < MAX_CHUNK_SIZE {
        let start_flag = {
            let mut b = [0u8; 1];
            if r.read_exact(&mut b).is_err() { break }
            b[0]
        };
        if start_flag != b':' {
            break;
        }

        let len = r.read_u32::<LittleEndian>()? as usize;
        let mut buf = vec![0u8; len];
        r.read_exact(&mut buf)?;
        if buf.is_empty() {
            return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "chunk blob truncated"));
        }
        if buf.last() == Some(&b'\n') { buf.pop(); }  // LF 제거

        if buf.len() < 8 {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "chunk too short"));
        }

        /* ── 버퍼 → ChunkData 매핑 ──────────────────── */
        let cd = ChunkData {
            length:    len as u32,
            magic:     u32::from_le_bytes(buf[0..4].try_into().unwrap()),
            x:         buf[4],
            y:         buf[5],
            z:         buf[6],
            data_type: buf[7],
            data:      buf[8..].to_vec(),
        };
        chunks.push(cd);

        r.seek(SeekFrom::Current(1))?;

        let mut peek_buf = [0u8; 1];
        if r.read_exact(&mut peek_buf).is_ok() && peek_buf[0] == b'+' {
            // 청크 연결 플래그
        } else {
            // 연결플래그가 아닐경우 커서 되돌림
            r.seek(SeekFrom::Current(-1))?;
        }

    }

    Ok(chunks)
}

fn parse_chunk_data<R: BufRead + Seek>(r: &mut R) -> io::Result<Chunk> {
    let mut chunk = Chunk::default();

    loop {
        match r.fill_buf()?.first().copied() {
            None | Some(b'[') => break,  // 섹션 끝
            _ => {}
        }

        let (key, sep) = match read_key_and_sep(r)? {
            Some(v) => v,
            None    => break,
        };

        if sep == b'=' {
            let val = read_text_line(r)?;
            if key == "version" {
                chunk.version = val;
            }
            continue;
        }

        /* ':'  → 바이너리 블록 직접 파싱 */
        if key == "chunk" {
            chunk.chunk = parse_chunk_detail(r)?;
        } else {
            // 다른 키의 경우 데이터를 읽고 무시
            let len = r.read_u32::<LittleEndian>()? as usize;
            const MAX: usize = 64 * 1024 * 1024;
            if len > MAX {
                return Err(io::Error::new(io::ErrorKind::InvalidData, "binary blob too large"));
            }
            let mut data = vec![0u8; len];
            r.read_exact(&mut data)?;
            
            // 줄바꿈 처리
            let mut nl = [0u8; 1];
            if r.read_exact(&mut nl).is_ok() {
                if nl[0] == b'\r' {
                    r.read_exact(&mut nl)?;
                } else if nl[0] != b'\n' {
                    r.seek(SeekFrom::Current(-1))?;
                }
            }
        }
        /* else: 모르는 키면 buf 무시 */
    }
    // println!("chunk: {:?}", chunk);
    Ok(chunk)
}

fn parse_entity_detail<R: BufRead + Seek>(r: &mut R) -> std::io::Result<Vec<EntityData>> {
    r.seek(SeekFrom::Current(-1))?;

    let mut entities = Vec::new();

    loop {
        let start_flag = {
            let mut b = [0u8; 1];
            if r.read_exact(&mut b).is_err() { break }
            b[0]
        };
        if start_flag != b':' {
            break;
        }

        let len = r.read_u32::<LittleEndian>()? as usize;
        let mut buf = vec![0u8; len];
        r.read_exact(&mut buf)?;
        if buf.is_empty() {
            return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "chunk blob truncated"));
        }
        if buf.last() == Some(&b'\n') { buf.pop(); }  // LF 제거
        entities.push(EntityData { magic: buf });
        
        //End Byte
        r.seek(SeekFrom::Current(1))?;

        let mut peek_buf = [0u8; 1];
        if r.read_exact(&mut peek_buf).is_ok() && peek_buf[0] == b'+' {
            // 청크 연결 플래그
        } else {
            // 연결플래그가 아닐경우 커서 되돌림
            r.seek(SeekFrom::Current(-1))?;
            break;
        }
    }
    Ok(entities)
}

fn parse_entity_data<R: BufRead + Seek>(r: &mut R) -> std::io::Result<Entity> {
    let mut entity = Entity::default();

    loop {
        match r.fill_buf()?.first().copied() {
            None | Some(b'[') => break,
            _ => {}
        }

        let (key, sep) = match read_key_and_sep(r)? {
            Some(v) => v,
            None    => break,
        };

        if sep == b'=' {
            let val = read_text_line(r)?;
            match key.as_str() {
                "version" => entity.version = val,
                _ => {}
            }
        } 

        if key == "entity" {
            entity.entity = parse_entity_detail(r)?;

        }
        

    }

    Ok(entity)
}

fn parse_water_data<R: BufRead + Seek>(r: &mut R) -> std::io::Result<Water> {
    let mut water = Water::default();

    loop {
        match r.fill_buf()?.first().copied() {
            None | Some(b'[') => break,
            _ => {}
        }


        let (key, sep) = match read_key_and_sep(r)? {
            Some(v) => v,
            None    => break,
        };

        if sep == b'=' {
            let val = read_text_line(r)?;
            match key.as_str() {
                "version" => water.version = val,
                "frontier_count" => water.frontier_count = val,
                _ => {}
            }
        }
        
    }

    // println!("water: {:?}", water);
    Ok(water)
}

fn parse_script_data<R: BufRead + Seek>(r: &mut R) -> std::io::Result<Script> {
    let mut script = Script::default();
    let mut temp_data: HashMap<usize, ScriptData> = HashMap::new();

    let regex_name= Regex::new(r"^game_name_(\d+)$").unwrap();
    let regex_content = Regex::new(r"^game_content_(\d+)$").unwrap();

    loop {
        match r.fill_buf()?.first().copied() {
            None | Some(b'[') => break,
            _ => {}
        }

        let (key, sep) = match read_key_and_sep(r)? {
            Some(v) => v,
            None    => break,
        };

        if sep == b'=' {
            let val = read_text_line(r)?;
            match key.as_str() {
                "version" => script.version = val,
                _ => {}
            }
        } else {
            // 바이너리 데이터
            let len = r.read_u32::<LittleEndian>()? as usize;

            const MAX_BIN: usize = 16 * 1024 * 1024;
            if len > MAX_BIN {
                return Err(io::Error::new(io::ErrorKind::InvalidData, "binary blob too large"));
            }
            
            // len바이트만큼 읽기
            let mut data = vec![0u8; len];
            r.read_exact(&mut data)?;

            /* 줄바꿈(LF 또는 CRLF) 소비 */
            let mut nl = [0u8; 1];
            if r.read_exact(&mut nl).is_ok() {
                if nl[0] == b'\r' {
                    r.read_exact(&mut nl)?;        // 기대하는 LF
                } else if nl[0] != b'\n' {
                    /* 예상치 못한 바이트 → 되돌려서 다음 루프에서 처리 */
                    r.seek(SeekFrom::Current(-1))?;
                }
            }

            if let Some(index) = key.strip_prefix("game_name_").and_then(|s| s.parse::<usize>().ok()) {
                let name = String::from_utf8_lossy(&data).to_string();
                temp_data.entry(index).or_default().game_name = name;
            } else if let Some(index) = key.strip_prefix("game_content_").and_then(|s| s.parse::<usize>().ok()) {
                let content = String::from_utf8_lossy(&data).into_owned();
                temp_data.entry(index).or_default().game_content = content;
            } else {
                match key.as_str() {
                "spec" => script.spec = data,
                "game_size" => script.game_size = data,
                _ => {}
                }
            }
        }
    }
    let mut entries: Vec<(usize, ScriptData)> = temp_data.into_iter().collect();
    entries.sort_by_key(|(idx, _)| *idx);
    script.script = entries.into_iter().map(|(_, data)| data).collect();

    // println!("script: {:?}", script);
    Ok(script)
}

fn parse_treeview_data<R: BufRead + Seek>(r: &mut R) -> std::io::Result<Treeview> {
    let mut treeview = Treeview::default();

    loop {
        match r.fill_buf()?.first().copied() {
            None | Some(b'[') => break,
            _ => {}
        }

        let (key, sep) = match read_key_and_sep(r)? {
            Some(v) => v,
            None    => break,
        };

        if sep == b'=' {
            let val = read_text_line(r)?;
            match key.as_str() {
                "version" => treeview.version = val,
                _ => {}
            }
        } else {
            // 바이너리 데이터
            let len = r.read_u32::<LittleEndian>()? as usize;
            let mut data = vec![0u8; len];
            r.read_exact(&mut data)?;

            /* 줄바꿈(LF 또는 CRLF) 소비 */
            let mut nl = [0u8; 1];
            if r.read_exact(&mut nl).is_ok() {
                if nl[0] == b'\r' {
                    r.read_exact(&mut nl)?;        // 기대하는 LF
                } else if nl[0] != b'\n' {
                    /* 예상치 못한 바이트 → 되돌려서 다음 루프에서 처리 */
                    r.seek(SeekFrom::Current(-1))?;
                }
            }
            match key.as_str() {
                "treeview" => treeview.treeview.push(TreeviewData { data }),
                _ => {}
            }
        }
    }
    // println!("treeview: {:?}", treeview);
    Ok(treeview)
}


pub fn parse_dec_data<P: AsRef<Path>>(path: P) -> io::Result<VoxelData> {
    let file   = File::open(path)?;
    let mut r  = BufReader::new(file);
    let mut vd = VoxelData::default();

    while let Some(kind) = find_next_header(&mut r)? {
        match kind {
            SectionKind::GlobalData => vd.global_data = Some(parse_global_data(&mut r)?),
            SectionKind::Chunk      => vd.chunk       = Some(parse_chunk_data(&mut r)?),
            SectionKind::Entity     => vd.entity      = Some(parse_entity_data(&mut r)?),
            SectionKind::Water      => vd.water       = Some(parse_water_data(&mut r)?),
            SectionKind::Script     => vd.script      = Some(parse_script_data(&mut r)?),
            // SectionKind::Script     => {}
            SectionKind::Treeview   => vd.treeview    = Some(parse_treeview_data(&mut r)?),
            SectionKind::Unknown(_) => { /* skip */ }
        }
    }
    // println!("vd: {:?}", vd);
    Ok(vd)
}