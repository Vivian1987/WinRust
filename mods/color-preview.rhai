// name: Hex color preview
// author: Resolutefemi
// description: Converts #RRGGBB hex codes to rgb(r, g, b) inline in Alt+Space
// permissions:

fn hex_val(c) {
    let s = "0123456789abcdef";
    s.index_of(c)
}

search q {
    let s = q.trim().to_lower();
    if !s.starts_with("#") || s.len() != 7 { return [] }
    let r1 = hex_val(s.sub_string(1, 1));
    let r2 = hex_val(s.sub_string(2, 1));
    let g1 = hex_val(s.sub_string(3, 1));
    let g2 = hex_val(s.sub_string(4, 1));
    let b1 = hex_val(s.sub_string(5, 1));
    let b2 = hex_val(s.sub_string(6, 1));
    if r1 < 0 || r2 < 0 || g1 < 0 || g2 < 0 || b1 < 0 || b2 < 0 { return [] }
    let r = r1 * 16 + r2;
    let g = g1 * 16 + g2;
    let b = b1 * 16 + b2;
    let rgb = `rgb(${r}, ${g}, ${b})`;
    [#{ title: rgb, subtitle: `Copy RGB for ${s.to_upper()}`, copy: rgb }]
}
