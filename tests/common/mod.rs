//! Small sources made for the tests.

#![allow(dead_code)]

use std::io::Write;
use std::path::{Path, PathBuf};

pub fn temp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("sheaf-convert-test-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// A small EPUB 3 book with two chapters, a Bible reference and an optional DRM marker.
pub fn epub(dir: &Path, locked: bool) -> PathBuf {
    let p = dir.join(if locked { "locked.epub" } else { "Abide.epub" });
    let mut z = zip::ZipWriter::new(std::fs::File::create(&p).unwrap());
    let stored = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    let mut put = |name: &str, body: &str| {
        z.start_file(name, stored).unwrap();
        z.write_all(body.as_bytes()).unwrap();
    };
    put("mimetype", "application/epub+zip");
    put(
        "META-INF/container.xml",
        r#"<?xml version="1.0"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#,
    );
    if locked {
        put("META-INF/encryption.xml", r#"<?xml version="1.0"?><encryption xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><EncryptedData xmlns="http://www.w3.org/2001/04/xmlenc#"><EncryptionMethod Algorithm="http://www.w3.org/2001/04/xmlenc#aes128-cbc"/><CipherData><CipherReference URI="OEBPS/one.xhtml"/></CipherData></EncryptedData></encryption>"#);
    }
    put(
        "OEBPS/content.opf",
        r#"<?xml version="1.0"?><package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="id"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:identifier id="id">urn:uuid:12345678-1234-1234-1234-123456789abc</dc:identifier><dc:title>Abide in Christ</dc:title><dc:creator>Andrew Murray</dc:creator><dc:language>en</dc:language><dc:rights>Public domain in the USA.</dc:rights><meta property="dcterms:modified">2020-01-01T00:00:00Z</meta></metadata><manifest><item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/><item id="one" href="one.xhtml" media-type="application/xhtml+xml"/><item id="two" href="two.xhtml" media-type="application/xhtml+xml"/></manifest><spine><itemref idref="one"/><itemref idref="two"/></spine></package>"#,
    );
    put(
        "OEBPS/nav.xhtml",
        r#"<?xml version="1.0"?><html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops"><head><title>Contents</title></head><body><nav epub:type="toc"><ol><li><a href="one.xhtml">All Ye That Have Come</a></li><li><a href="two.xhtml">Abiding Every Moment</a></li></ol></nav></body></html>"#,
    );
    put(
        "OEBPS/one.xhtml",
        r#"<?xml version="1.0"?><html xmlns="http://www.w3.org/1999/xhtml"><head><title>One</title></head><body><h2>All Ye That Have Come</h2><p>Come unto me, all ye that labour (Matthew 11:28), and abide in me as I in you.</p></body></html>"#,
    );
    put(
        "OEBPS/two.xhtml",
        r#"<?xml version="1.0"?><html xmlns="http://www.w3.org/1999/xhtml"><head><title>Two</title></head><body><h2>Abiding Every Moment</h2><p>In that day sing ye unto her, A vineyard of red wine. I the Lord do keep it; I will water it every moment.</p></body></html>"#,
    );
    z.finish().unwrap();
    p
}

/// A one-book USFM Bible (Jude, KJV numbering).
pub fn usfm(dir: &Path) -> PathBuf {
    let d = dir.join("eng-test");
    std::fs::create_dir_all(&d).unwrap();
    let mut s = String::from("\\id JUD Test Bible\n\\h Jude\n\\mt1 Jude\n\\c 1\n\\p\n");
    for v in 1..=25 {
        s.push_str(&format!("\\v {v} Verse {v} of the letter of Jude.\n"));
    }
    std::fs::write(d.join("66-JUDtest.usfm"), s).unwrap();
    d
}

/// A USFM Jude in folder `name` whose verses each have distinctive words;
/// with `swap`, verses 11 and 12 trade places (the counts still match the KJV).
pub fn jude(dir: &Path, name: &str, swap: bool) -> PathBuf {
    let d = dir.join(name);
    std::fs::create_dir_all(&d).unwrap();
    let words = ["apple", "barley", "cedar", "olive", "myrtle", "almond", "fig", "lentil", "hyssop", "willow"];
    let line = |v: usize| format!("Concerning the {} harvest, the {} gathering, and the {} threshing floor.", words[v % 10], words[(v * 3) % 10], words[(v * 7) % 10]);
    let mut s = String::from("\\id JUD\n\\c 1\n\\p\n");
    for v in 1..=25 {
        let text = match (swap, v) {
            (true, 11) => 12,
            (true, 12) => 11,
            _ => v,
        };
        s.push_str(&format!("\\v {v} {}\n", line(text)));
    }
    std::fs::write(d.join("66-JUD.usfm"), s).unwrap();
    d
}

/// A USFM Jude in folder `name` whose words carry Strong's numbers:
/// `number(verse, word)` for words 1 to 4 of each verse.
pub fn jude_tagged(dir: &Path, name: &str, number: &dyn Fn(usize, usize) -> String) -> PathBuf {
    let d = dir.join(name);
    std::fs::create_dir_all(&d).unwrap();
    let words = ["apple", "barley", "cedar", "olive", "myrtle", "almond", "fennel", "lentil", "hyssop", "willow"];
    let mut s = String::from("\\id JUD\n\\c 1\n\\p\n");
    for v in 1..=25 {
        s.push_str(&format!("\\v {v} Concerning"));
        for i in 1..=4 {
            s.push_str(&format!(" \\w {}|strong=\"{}\"\\w*", words[(v + i) % 10], number(v, i)));
        }
        s.push_str(" harvest.\n");
    }
    std::fs::write(d.join("66-JUD.usfm"), s).unwrap();
    d
}

/// A converted file to read: a `.sheaf` file as it is, a pack unpacked as
/// Barley unpacks it (into a file of its own in the temporary folder).
pub fn unpacked(p: &Path) -> PathBuf {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static N: AtomicUsize = AtomicUsize::new(0);
    if !sheaf_pack::unsigned::is_pack(p) {
        return p.to_path_buf();
    }
    let out = std::env::temp_dir().join(format!("sheaf-convert-test-{}-unpacked-{}.sheaf", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
    let _ = std::fs::remove_file(&out);
    sheaf_pack::unsigned::install_unsigned(p, &out).unwrap();
    out
}
