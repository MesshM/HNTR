const R2_X: f32 = 0.754_877_6;
const R2_Y: f32 = 0.569_840_25;

pub(crate) fn r2(index: u32) -> [f32; 2] {
    [R2_X, R2_Y].map(|step| {
        let at = (index as f32).mul_add(step, 0.5);
        at - at.floor() - 0.5
    })
}

pub(crate) fn halton_jitter(index: u32, count: u32) -> [f32; 2] {
    let i = (index % count.max(1)) as i32 + 1;
    [super::control::halton(i, 2) - 0.5, super::control::halton(i, 3) - 0.5]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sequences_have_enough_phases_and_stay_inside_the_pixel() {
        let set: std::collections::HashSet<[u32; 2]> = (0..32).map(|i| halton_jitter(i, 32).map(f32::to_bits)).collect();
        assert_eq!(set.len(), 32);
        assert_eq!(halton_jitter(32, 32), halton_jitter(0, 32));
        assert_eq!(halton_jitter(0, 32)[0], 0.0);
        for i in 0..4096 {
            for v in halton_jitter(i, 72).into_iter().chain(r2(i)) {
                assert!((-0.5..0.5).contains(&v), "{i}: {v}");
            }
        }
        assert_eq!(r2(0), [0.0, 0.0]);
        assert!((r2(1)[0] + 0.245_122_4).abs() < 1e-6 && (r2(1)[1] + 0.430_159_75).abs() < 1e-6);
    }
}
