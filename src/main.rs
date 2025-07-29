mod parse;

fn main() {
    let args: Vec<String> = std::env::args().collect();

    let file_path = if args.len() > 1 {
        &args[1]
    } else {
        "test/test.dec_data"
    };

    // match parse::parse_dec_data(file_path) {
    //     Ok(_) => println!("파싱 완료"),
    //     Err(e) => println!("파싱 실패: {}", e),
    // }

    parse::parse_dec_data(file_path).unwrap();
}
