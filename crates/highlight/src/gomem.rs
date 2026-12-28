//! Go 1.27 이 슬라이스에 잡는 용량(`runtime/slice.go`·`runtime/msize.go`). 용량에 따라 결과가 달라지는 두 자리
//! (haxe 의 상태 더미, 끝을 넘어 자르는 raku 의 글)를 Go 판과 같게 하는 데만 쓴다.

/// `gc.SizeClassToSize`
const CLASSES: [usize; 68] = [
    0, 8, 16, 24, 32, 48, 64, 80, 96, 112, 128, 144, 160, 176, 192, 208, 224, 240, 256, 288, 320, 352, 384, 416, 448, 480, 512,
    576, 640, 704, 768, 896, 1024, 1152, 1280, 1408, 1536, 1792, 2048, 2304, 2688, 3072, 3200, 3456, 4096, 4864, 5376, 6144,
    6528, 6784, 6912, 8192, 9472, 9728, 10240, 10880, 12288, 13568, 14336, 16384, 18432, 19072, 20480, 21760, 24576, 27264,
    28672, 32768,
];
const HEADER: usize = 8;
const PAGE: usize = 8192;

/// `roundupsize`: 달라고 한 크기에 실제로 잡는 크기. `noscan` 은 안에 포인터가 없다는 뜻이다.
fn round_up_size(size: usize, noscan: bool) -> usize {
    if size > 32768 - HEADER {
        return size.next_multiple_of(PAGE);
    }
    let header = if !noscan && size > 512 { HEADER } else { 0 };
    let class = CLASSES.partition_point(|&c| c < size + header);
    CLASSES[class] - header
}

/// 꽉 찬 `[]string`(용량 `cap`)에 하나를 더 붙일 때의 새 용량.
pub(crate) fn grow_strings(cap: usize) -> usize {
    let want = if cap == 0 {
        1
    } else if cap < 256 {
        cap * 2
    } else {
        cap + (cap + 3 * 256) / 4
    };
    round_up_size(want * 16, false) / 16
}

/// `[]rune(s)` 의 용량. `len` 은 글자 수.
pub(crate) fn rune_cap(len: usize) -> usize {
    round_up_size(len * 4, true) / 4
}
