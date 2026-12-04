use criterion::{Criterion, black_box, criterion_group, criterion_main};
use dvd_ripper::domain::entities::disc::DvdTitleInfo;
use dvd_ripper::domain::heuristics::cluster_detector::rank_best_title_from_slice;
use dvd_ripper::domain::heuristics::telecine::{CadenceAnalyzer, FieldOrder, TelecineMetrics};
use dvd_ripper::domain::heuristics::tv_detector::detect_tv_episodes_from_titles;
use dvd_ripper::domain::value_objects::sanitize_filename;
use dvd_ripper::infrastructure::ffmpeg::parse_ffmpeg_progress_line;
use dvd_ripper::infrastructure::ffmpeg::progress_parser::parse_ffmpeg_progress_bytes;
use dvd_ripper::infrastructure::optical::ifo_parser::parse_vmg_title_table;
use dvd_ripper::infrastructure::optical::iso_archiver::{
    copy_sectors_with_progress, rescue_sectors_with_progress,
};
use dvd_ripper::infrastructure::pipeline::stream_tee::tee_stream;
use dvd_ripper::infrastructure::storage::hash::{Sha256, fnv1a_64, fnv1a_128_interleaved_hex};
use dvd_ripper::infrastructure::system::http::escape_json_str;
use std::io::Cursor;

fn bench_ffmpeg_progress_parser(c: &mut Criterion) {
    let raw_line = "frame= 1250 fps= 48.5 q=28.0 size= 15360kB time=00:01:30.50 bitrate=1389.2kbits/s speed= 1.95x";
    let raw_bytes = raw_line.as_bytes();

    let mut group = c.benchmark_group("ffmpeg_progress_parser");

    group.bench_function("parse_ffmpeg_progress_line_str", |b| {
        b.iter(|| {
            let res = parse_ffmpeg_progress_line(black_box(raw_line));
            black_box(res);
        })
    });

    group.bench_function("parse_ffmpeg_progress_bytes_zero_alloc", |b| {
        b.iter(|| {
            let res = parse_ffmpeg_progress_bytes(black_box(raw_bytes));
            black_box(res);
        })
    });

    group.finish();
}

fn bench_sector_copy_and_rescue(c: &mut Criterion) {
    let total_size = 4 * 1024 * 1024;
    let data = vec![0xAAu8; total_size];

    let mut group = c.benchmark_group("sector_io");

    group.bench_function("copy_sectors_with_progress_4mb", |b| {
        b.iter(|| {
            let reader = Cursor::new(&data);
            let mut writer = Cursor::new(Vec::with_capacity(total_size));
            let copied = copy_sectors_with_progress(
                black_box(reader),
                black_box(&mut writer),
                black_box(Some(total_size as u64)),
                black_box(None),
                |_, _, _| {},
            )
            .unwrap();
            black_box(copied);
        })
    });

    group.bench_function("rescue_sectors_with_progress_4mb", |b| {
        b.iter(|| {
            let reader = Cursor::new(&data);
            let mut writer = Cursor::new(Vec::with_capacity(total_size));
            let map = rescue_sectors_with_progress(
                black_box(reader),
                black_box(&mut writer),
                black_box(Some(total_size as u64)),
                2,
                None,
                |_, _, _| {},
            )
            .unwrap();
            black_box(map);
        })
    });

    group.bench_function("tee_stream_1mb", |b| {
        let payload = vec![0x55u8; 1024 * 1024];
        b.iter(|| {
            let reader = Cursor::new(&payload);
            let mut s1 = Vec::with_capacity(payload.len());
            let mut s2 = Vec::with_capacity(payload.len());
            let n = tee_stream(black_box(reader), &mut s1, &mut s2, None).unwrap();
            black_box(n);
        })
    });

    group.finish();
}

fn bench_hashing_and_sanitization(c: &mut Criterion) {
    let payload = vec![0x42u8; 64 * 1024];
    let dirty_name = "  Lord of the Rings: The Two Towers? <Extended> / ..CON..  ";
    let json_input = "Hello \"world\"\nLine 2 \\ path\twith control chars \x07";

    let mut group = c.benchmark_group("hashing_and_text");

    group.bench_function("sha256_64kb", |b| {
        b.iter(|| {
            let mut hasher = Sha256::new();
            hasher.update(black_box(&payload));
            black_box(hasher.finalize_hex());
        })
    });

    group.bench_function("fnv1a_64_64kb", |b| {
        b.iter(|| black_box(fnv1a_64(black_box(&payload))))
    });

    group.bench_function("fnv1a_128_interleaved_64kb", |b| {
        b.iter(|| {
            black_box(fnv1a_128_interleaved_hex(
                black_box(&payload),
                black_box(&payload),
            ))
        })
    });

    group.bench_function("sanitize_filename", |b| {
        b.iter(|| black_box(sanitize_filename(black_box(dirty_name))))
    });

    group.bench_function("escape_json_str", |b| {
        b.iter(|| black_box(escape_json_str(black_box(json_input))))
    });

    group.finish();
}

fn bench_heuristics_and_ifo(c: &mut Criterion) {
    let mut titles = Vec::with_capacity(100);
    for i in 1..=100 {
        let duration = if i % 10 == 0 {
            5400.0
        } else if i % 3 == 0 {
            2700.0
        } else {
            120.0
        };
        titles.push(DvdTitleInfo {
            title_num: i,
            duration_secs: duration,
        });
    }

    // Synthetic VIDEO_TS.IFO with 20 titles in TT_SRPT at sector 1 (offset 2048)
    let mut ifo = vec![0u8; 4096];
    ifo[..12].copy_from_slice(b"DVDVIDEO-VMG");
    ifo[0xC4..0xC8].copy_from_slice(&1u32.to_be_bytes());
    let tt_off = 2048usize;
    let num_titles = 20u16;
    ifo[tt_off..tt_off + 2].copy_from_slice(&num_titles.to_be_bytes());
    for i in 0..num_titles as usize {
        let entry = tt_off + 8 + i * 12;
        ifo[entry + 6] = 1; // vtsn
        ifo[entry + 7] = (i + 1) as u8; // vts_ttn
    }

    let telecine_metrics = TelecineMetrics {
        total_frames: 600,
        rff_frames: 0,
        combed_frames: 240,
        reported_field_order: FieldOrder::TopFieldFirst,
        frame_rate: 29.97,
        sequence_progressive: false,
    };

    let mut group = c.benchmark_group("heuristics_and_ifo");

    group.bench_function("cluster_detector_theatrical_ranking", |b| {
        b.iter(|| {
            let res = rank_best_title_from_slice(black_box(&titles), black_box(Some(5400.0)));
            black_box(res);
        })
    });

    group.bench_function("tv_detector_episode_detection", |b| {
        b.iter(|| {
            let res = detect_tv_episodes_from_titles(
                black_box(&titles),
                black_box("Stargate SG-1"),
                1,
                1,
                None,
            );
            black_box(res);
        })
    });

    group.bench_function("cadence_analyzer_classify_and_recommend", |b| {
        b.iter(|| {
            let cadence = CadenceAnalyzer::classify(black_box(&telecine_metrics));
            let rec = CadenceAnalyzer::recommend_filter(&cadence, None);
            black_box(rec);
        })
    });

    group.bench_function("ifo_parse_vmg_title_table", |b| {
        b.iter(|| {
            let res = parse_vmg_title_table(black_box(&ifo));
            black_box(res);
        })
    });

    group.finish();
}

criterion_group!(
    benches,
    bench_ffmpeg_progress_parser,
    bench_sector_copy_and_rescue,
    bench_hashing_and_sanitization,
    bench_heuristics_and_ifo
);
criterion_main!(benches);
