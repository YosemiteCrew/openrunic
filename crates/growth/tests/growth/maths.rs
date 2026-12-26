//! The arithmetic on its own.

use openrunic_growth::lms::{Lms, percentile_of, z_of};

fn close(one: f64, other: f64, within: f64) -> bool {
    (one - other).abs() < within
}

#[test]
fn the_median_is_the_50th_percentile_and_a_z_of_zero() {
    let lms = Lms {
        l: -0.3,
        m: 12.5,
        s: 0.1,
    };
    assert!(close(lms.z(12.5).unwrap(), 0.0, 1e-10));
    assert!(close(percentile_of(0.0), 50.0, 1e-5));
}

/// Dividing by an L of zero is the mistake that branch is there to prevent.
#[test]
fn an_l_of_exactly_zero_is_not_divided_by() {
    let lms = Lms {
        l: 0.0,
        m: 10.0,
        s: 0.2,
    };
    assert_eq!(lms.z(10.0), Some(0.0));
    assert!(close(lms.z(10.0 * 0.2_f64.exp()).unwrap(), 1.0, 1e-10));
    assert!(close(lms.value_at(1.0), 10.0 * 0.2_f64.exp(), 1e-10));
}

#[test]
fn the_two_directions_undo_each_other() {
    for lms in [
        Lms {
            l: -1.6,
            m: 16.5,
            s: 0.08,
        },
        Lms {
            l: 0.0,
            m: 10.0,
            s: 0.2,
        },
        Lms {
            l: 1.8,
            m: 3.5,
            s: 0.15,
        },
    ] {
        for z in [-3.0, -1.0, 0.0, 1.5, 2.7] {
            assert!(
                close(lms.z(lms.value_at(z)).unwrap(), z, 1e-8),
                "{lms:?} at {z}"
            );
        }
    }
}

#[test]
fn a_z_score_matches_the_normal_distribution_at_its_landmarks() {
    for (z, percentile) in [
        (-3.0, 0.134_99),
        (-1.959_964, 2.5),
        (-1.0, 15.865_525),
        (0.674_49, 75.0),
        (1.0, 84.134_475),
        (1.959_964, 97.5),
    ] {
        assert!(
            close(percentile_of(z), percentile, 1e-4),
            "{z}: {}",
            percentile_of(z)
        );
        let back = z_of(percentile).unwrap();
        assert!(close(back, z, 1e-4), "{percentile}: {back}");
    }
}

#[test]
fn a_percentile_has_a_z_score_only_strictly_between_0_and_100() {
    for percentile in [0.0, 100.0, -1.0, 100.1, f64::NAN, f64::INFINITY] {
        assert_eq!(z_of(percentile), None, "{percentile}");
    }
    assert!(z_of(0.01).unwrap() < -3.7);
    assert!(z_of(99.99).unwrap() > 3.7);
}
