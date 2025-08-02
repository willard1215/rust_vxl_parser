mod parse;
mod serializer;

use flate2::read::DeflateDecoder;
use std::io::Read;

// parse 모듈의 구조체들을 re-export
pub use parse::{
    VoxelData, GlobalData, Chunk, ChunkData, Entity, 
    Water, Script, ScriptData, Treeview, TreeviewData
};

fn try_decompress_type8(data: &[u8]) -> Option<Vec<u8>> {
    println!("    원본 데이터 처음 20바이트: {}", 
        data.iter().take(20).map(|b| format!("{:02X}", b)).collect::<Vec<_>>().join(" "));
    
    // 더 정교한 LZ4 raw block 헤더 분석
    if data.len() >= 8 {
        // 패턴 1: [압축크기(4)][원본크기(4)] - 리틀엔디언
        let compressed_size = u32::from_le_bytes([data[0], data[1], data[2], data[3]]) as usize;
        let uncompressed_size = u32::from_le_bytes([data[4], data[5], data[6], data[7]]) as usize;
        
        println!("    헤더 패턴1: 압축={}, 원본={}", compressed_size, uncompressed_size);
        
        // 실제 데이터 크기와 비교하여 합리적인지 확인
        if compressed_size > 0 && compressed_size < data.len() && 
           uncompressed_size > 0 && uncompressed_size < 10_000_000 {
            let payload = &data[8..8 + compressed_size];
            match lz4::block::decompress(payload, Some(uncompressed_size as i32)) {
                Ok(decompressed) => {
                    println!("    ✓ LZ4 raw block (패턴1) 성공! 크기: {}", decompressed.len());
                    return Some(decompressed);
                }
                Err(e) => println!("    ✗ LZ4 raw block (패턴1) 실패: {}", e),
            }
        }
        
        // 패턴 2: [원본크기(4)][압축크기(4)] - 순서 바뀜
        let uncompressed_size2 = compressed_size;
        let compressed_size2 = uncompressed_size;
        
        if compressed_size2 > 0 && compressed_size2 < data.len() && 
           uncompressed_size2 > 0 && uncompressed_size2 < 10_000_000 {
            let payload = &data[8..8 + compressed_size2];
            match lz4::block::decompress(payload, Some(uncompressed_size2 as i32)) {
                Ok(decompressed) => {
                    println!("    ✓ LZ4 raw block (패턴2-순서바뀜) 성공! 크기: {}", decompressed.len());
                    return Some(decompressed);
                }
                Err(_) => println!("    ✗ LZ4 raw block (패턴2-순서바뀜) 실패"),
            }
        }
    }
    
    // 패턴 3: 첫 4바이트만 압축크기로 사용, 나머지는 전체 페이로드
    if data.len() >= 4 {
        let compressed_size = u32::from_le_bytes([data[0], data[1], data[2], data[3]]) as usize;
        
        // 헤더 크기를 다양하게 시도 (4, 8, 12, 16, 20바이트)
        for header_size in [4, 8, 12, 16, 20] {
            if data.len() > header_size {
                let remaining_size = data.len() - header_size;
                
                // compressed_size가 남은 데이터 크기와 일치하거나 비슷한지 확인
                if compressed_size > 0 && 
                   (compressed_size == remaining_size || 
                    (compressed_size > remaining_size * 8 / 10 && compressed_size < remaining_size * 12 / 10)) {
                    
                    let payload = &data[header_size..];
                    println!("    시도: 헤더{}바이트, 압축크기={}, 페이로드={}바이트", 
                            header_size, compressed_size, payload.len());
                    
                    // 원본 크기 없이 LZ4 시도
                    match lz4::block::decompress(payload, None) {
                        Ok(decompressed) => {
                            println!("    ✓ LZ4 raw block (패턴3-{}바이트헤더) 성공! 크기: {}", 
                                    header_size, decompressed.len());
                            return Some(decompressed);
                        }
                        Err(_) => {},
                    }
                    
                    // 추정 원본 크기로 시도 (압축 크기의 2~10배)
                    for ratio in [2, 3, 4, 5, 8, 10] {
                        let estimated_uncompressed = compressed_size * ratio;
                        match lz4::block::decompress(payload, Some(estimated_uncompressed as i32)) {
                            Ok(decompressed) => {
                                println!("    ✓ LZ4 raw block (패턴3-{}바이트헤더, 추정원본{}배) 성공! 크기: {}", 
                                        header_size, ratio, decompressed.len());
                                return Some(decompressed);
                            }
                            Err(_) => {},
                        }
                    }
                }
            }
        }
    }
    
    // 1. 기본 LZ4 시도
    match lz4::block::decompress(data, None) {
        Ok(decompressed) => {
            println!("    ✓ LZ4 압축해제 성공! 크기: {} bytes", decompressed.len());
            return Some(decompressed);
        }
        Err(_) => println!("    ✗ LZ4 압축해제 실패"),
    }
    
    // 다양한 오프셋으로 LZ4 시도
    for offset in [8, 16, 20, 24, 32] {
        if data.len() > offset {
            match lz4::block::decompress(&data[offset..], None) {
                Ok(decompressed) => {
                    println!("    ✓ LZ4 (헤더 {}바이트 제거) 압축해제 성공! 크기: {} bytes", offset, decompressed.len());
                    return Some(decompressed);
                }
                Err(_) => println!("    ✗ LZ4 (헤더 {}바이트 제거) 압축해제 실패", offset),
            }
        }
    }
    
    // 4. DEFLATE 시도
    {
        let mut decoder = DeflateDecoder::new(&data[..]);
        let mut decompressed = Vec::new();
        if decoder.read_to_end(&mut decompressed).is_ok() && !decompressed.is_empty() {
            println!("    ✓ DEFLATE 압축해제 성공! 크기: {} bytes", decompressed.len());
            return Some(decompressed);
        } else {
            println!("    ✗ DEFLATE 압축해제 실패");
        }
    }
    
    // 다양한 오프셋으로 DEFLATE 시도
    for offset in [8, 16, 20, 24, 32] {
        if data.len() > offset {
            let mut decoder = DeflateDecoder::new(&data[offset..]);
            let mut decompressed = Vec::new();
            if decoder.read_to_end(&mut decompressed).is_ok() && !decompressed.is_empty() {
                println!("    ✓ DEFLATE (헤더 {}바이트 제거) 압축해제 성공! 크기: {} bytes", offset, decompressed.len());
                return Some(decompressed);
            } else {
                println!("    ✗ DEFLATE (헤더 {}바이트 제거) 압축해제 실패", offset);
            }
        }
    }
    
    println!("    ✗ 모든 압축해제 방식 실패");
    None
}

fn analyze_type8_chunk_file() {
    println!("\n=== type8.chunk 파일 직접 분석 ===");
    match std::fs::read("test/type8.chunk") {
        Ok(data) => {
            println!("type8.chunk 파일 크기: {} bytes", data.len());
            if data.len() > 0 {
                let preview_len = std::cmp::min(64, data.len());
                let hex_preview: String = data[..preview_len]
                    .iter()
                    .map(|b| format!("{:02X}", b))
                    .collect::<Vec<String>>()
                    .join(" ");
                println!("처음 {}바이트: {}", preview_len, hex_preview);
                
                // 다양한 압축 해제 시도
                if let Some(decompressed) = try_decompress_type8(&data) {
                    println!("type8.chunk 파일 압축해제 성공!");
                    let output_path = "test/type8_chunk_decompressed.bin";
                    match std::fs::write(output_path, &decompressed) {
                        Ok(_) => println!("압축해제된 데이터를 {}에 저장했습니다", output_path),
                        Err(e) => println!("파일 저장 실패: {}", e),
                    }
                } else {
                    println!("type8.chunk 파일 압축해제 실패");
                }
            }
        }
        Err(e) => println!("type8.chunk 파일 읽기 실패: {}", e),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();

    let file_path = if args.len() > 1 {
        &args[1]
    } else {
        "test/Map_decompressed.dec_data"
    };

    // match parse::parse_dec_data(file_path) {
    //     Ok(_) => println!("파싱 완료"),
    //     Err(e) => println!("파싱 실패: {}", e),
    // }

    match parse::parse_dec_data(file_path) {
        Ok(vxl_data) => {
            let clone = vxl_data.clone();
            println!("{:?}", clone.chunk.unwrap().chunk[1]);
            // println!("{:?}", vxl_data.entity);
            // println!("{:?}", vxl_data.treeview);
            println!("파싱 완료");
            
            // Type8 chunk 데이터 압축해제 임시 코드
            if let Some(chunk_section) = &vxl_data.chunk {
                println!("전체 chunk 개수: {}", chunk_section.chunk.len());
                
                // chunk 타입 분포 확인
                let mut type_counts = std::collections::HashMap::new();
                for chunk in &chunk_section.chunk {
                    *type_counts.entry(chunk.data_type).or_insert(0) += 1;
                }
                
                println!("Chunk 타입 분포:");
                let mut types: Vec<_> = type_counts.iter().collect();
                types.sort_by_key(|(k, _)| *k);
                for (data_type, count) in types {
                    println!("  Type{}: {} 개", data_type, count);
                }
                
                let mut type8_count = 0;
                let mut successful_decompressions = 0;
                
                for (index, chunk) in chunk_section.chunk.iter().enumerate() {
                    if chunk.data_type == 8 {
                        type8_count += 1;
                        println!("Type8 chunk #{} - 인덱스: {}, 좌표: ({}, {}, {}), 데이터 크기: {} bytes", 
                                type8_count, index, chunk.x, chunk.y, chunk.z, chunk.data.len());
                        
                        // 다양한 압축해제 방식 시도
                        if let Some(decompressed_data) = try_decompress_type8(&chunk.data) {
                            successful_decompressions += 1;
                            
                            // 압축해제된 데이터의 처음 32바이트를 16진수로 출력
                            let preview_len = std::cmp::min(32, decompressed_data.len());
                            let hex_preview: String = decompressed_data[..preview_len]
                                .iter()
                                .map(|b| format!("{:02X}", b))
                                .collect::<Vec<String>>()
                                .join(" ");
                            println!("    → 압축해제된 데이터 미리보기 (처음 {}바이트): {}", preview_len, hex_preview);
                            
                            // 성공한 압축해제 방식이 DEFLATE라면 추가 분석
                            if successful_decompressions <= 3 {
                                println!("    → 성공한 압축해제 방식 추가 분석:");
                                
                                // 24바이트 헤더 제거 후 데이터 분석 (첫번째 chunk 기준)
                                if chunk.data.len() > 24 {
                                    let payload = &chunk.data[24..];
                                    println!("    → 24바이트 헤더 제거 후 페이로드 크기: {} bytes", payload.len());
                                    println!("    → 페이로드 처음 20바이트: {}", 
                                            payload.iter().take(20).map(|b| format!("{:02X}", b)).collect::<Vec<_>>().join(" "));
                                    
                                    // 이 페이로드에 대해 LZ4 시도
                                    match lz4::block::decompress(payload, None) {
                                        Ok(lz4_decompressed) => {
                                            println!("    → ✓ 24바이트 헤더 제거 후 LZ4 성공! 크기: {} bytes", lz4_decompressed.len());
                                            let preview_len = std::cmp::min(32, lz4_decompressed.len());
                                            let hex_preview: String = lz4_decompressed[..preview_len]
                                                .iter().map(|b| format!("{:02X}", b)).collect::<Vec<_>>().join(" ");
                                            println!("    → LZ4 결과 미리보기: {}", hex_preview);
                                        }
                                        Err(_) => println!("    → ✗ 24바이트 헤더 제거 후 LZ4 실패"),
                                    }
                                }
                                
                                // 20바이트 헤더 제거 후 데이터 분석 (네번째 chunk 기준)
                                if chunk.data.len() > 20 {
                                    let payload = &chunk.data[20..];
                                    println!("    → 20바이트 헤더 제거 후 페이로드 크기: {} bytes", payload.len());
                                    println!("    → 페이로드 처음 20바이트: {}", 
                                            payload.iter().take(20).map(|b| format!("{:02X}", b)).collect::<Vec<_>>().join(" "));
                                    
                                    // 이 페이로드에 대해 LZ4 시도  
                                    match lz4::block::decompress(payload, None) {
                                        Ok(lz4_decompressed) => {
                                            println!("    → ✓ 20바이트 헤더 제거 후 LZ4 성공! 크기: {} bytes", lz4_decompressed.len());
                                            let preview_len = std::cmp::min(32, lz4_decompressed.len());
                                            let hex_preview: String = lz4_decompressed[..preview_len]
                                                .iter().map(|b| format!("{:02X}", b)).collect::<Vec<_>>().join(" ");
                                            println!("    → LZ4 결과 미리보기: {}", hex_preview);
                                        }
                                        Err(_) => println!("    → ✗ 20바이트 헤더 제거 후 LZ4 실패"),
                                    }
                                }
                                
                                // 32바이트 헤더 제거 후 데이터 분석 (두번째 chunk 기준)
                                if chunk.data.len() > 32 {
                                    let payload = &chunk.data[32..];
                                    println!("    → 32바이트 헤더 제거 후 페이로드 크기: {} bytes", payload.len());
                                    println!("    → 페이로드 처음 20바이트: {}", 
                                            payload.iter().take(20).map(|b| format!("{:02X}", b)).collect::<Vec<_>>().join(" "));
                                    
                                    // 이 페이로드에 대해 LZ4 시도
                                    match lz4::block::decompress(payload, None) {
                                        Ok(lz4_decompressed) => {
                                            println!("    → ✓ 32바이트 헤더 제거 후 LZ4 성공! 크기: {} bytes", lz4_decompressed.len());
                                            let preview_len = std::cmp::min(32, lz4_decompressed.len());
                                            let hex_preview: String = lz4_decompressed[..preview_len]
                                                .iter().map(|b| format!("{:02X}", b)).collect::<Vec<_>>().join(" ");
                                            println!("    → LZ4 결과 미리보기: {}", hex_preview);
                                        }
                                        Err(_) => println!("    → ✗ 32바이트 헤더 제거 후 LZ4 실패"),
                                    }
                                }
                            }
                            
                            // 첫 번째 성공한 type8 chunk의 데이터를 파일로 저장
                            if successful_decompressions == 1 {
                                let output_path = "test/type8_decompressed.bin";
                                match std::fs::write(output_path, &decompressed_data) {
                                    Ok(_) => println!("    → 압축해제된 데이터를 {}에 저장했습니다", output_path),
                                    Err(e) => println!("    → 파일 저장 실패: {}", e),
                                }
                            }
                        }
                        
                        // 처음 5개만 상세 분석
                        if type8_count >= 5 {
                            break;
                        }
                    }
                }
                
                println!("총 Type8 chunk 개수: {}", type8_count);
                println!("성공적으로 압축해제된 chunk 개수: {}", successful_decompressions);
                
                if type8_count == 0 {
                    println!("Type8 chunk가 없습니다. 다른 테스트 파일을 시도해보세요.");
                }
            }
            
            // serializer::write_dec_data("test/test_output.dec_data", &vxl_data).unwrap();
            // println!("serializer 출력 완료: test/test_output.dec_data");
        }
        Err(e) => println!("파싱 실패: {}", e),
    }

    analyze_type8_chunk_file();

}
