//! A theme is a colour grade, a transition set, a pace and a title style.

#[derive(Clone, Copy, Debug)]
pub struct Theme {
    pub name: &'static str,
    pub description: &'static str,
    /// FFmpeg filter chain applied to every shot.
    pub grade: &'static str,
    /// `xfade` transition names, used in rotation.
    pub transitions: &'static [&'static str],
    pub transition_secs: f64,
    /// Preferred shot length; rounded to whole beats.
    pub shot_secs: f64,
    pub title_color: &'static str,
    /// Colour of the gap in split-screen layouts and of the opening and closing fade.
    pub background: &'static str,
    pub uppercase_title: bool,
    pub serif_title: bool,
    pub letterbox: bool,
}

const BASE: Theme = Theme {
    name: "",
    description: "",
    grade: "null",
    transitions: &["fade"],
    transition_secs: 0.4,
    shot_secs: 2.4,
    title_color: "white",
    background: "black",
    uppercase_title: false,
    serif_title: false,
    letterbox: false,
};

pub const THEMES: &[Theme] = &[
    Theme {
        name: "clean",
        description: "Natural colour, soft crossfades",
        grade: "eq=contrast=1.03:saturation=1.05",
        ..BASE
    },
    Theme {
        name: "minimal",
        description: "Quiet, light and unhurried",
        grade: "eq=brightness=0.02:contrast=0.97:saturation=0.88",
        transitions: &["fade", "fadewhite"],
        transition_secs: 0.6,
        shot_secs: 3.2,
        background: "white",
        ..BASE
    },
    Theme {
        name: "modern",
        description: "Crisp with sliding transitions",
        grade: "eq=contrast=1.1:saturation=1.1,unsharp=5:5:0.6",
        transitions: &["slideleft", "smoothup", "slideright", "smoothleft"],
        transition_secs: 0.3,
        shot_secs: 2.0,
        uppercase_title: true,
        ..BASE
    },
    Theme {
        name: "happy",
        description: "Warm, bright and bouncy",
        grade: "eq=brightness=0.03:contrast=1.04:saturation=1.35,colorbalance=rm=0.05:gm=0.02:bm=-0.04",
        transitions: &["circleopen", "slideup", "smoothright", "radial"],
        transition_secs: 0.35,
        shot_secs: 1.9,
        title_color: "0xFFE45C",
        ..BASE
    },
    Theme {
        name: "dark",
        description: "Moody, contrasty, slow fades through black",
        grade: "eq=brightness=-0.05:contrast=1.18:saturation=0.75,colorbalance=bs=0.08,vignette=PI/4",
        transitions: &["fadeblack"],
        transition_secs: 0.6,
        shot_secs: 2.8,
        uppercase_title: true,
        ..BASE
    },
    Theme {
        name: "vintage",
        description: "Faded film with grain",
        grade: "curves=preset=vintage,eq=saturation=0.8,noise=alls=9:allf=t,vignette=PI/4.5",
        transitions: &["fade", "dissolve"],
        transition_secs: 0.5,
        shot_secs: 2.6,
        title_color: "0xF3E3C3",
        serif_title: true,
        ..BASE
    },
    Theme {
        name: "cinematic",
        description: "Teal and orange with letterbox bars",
        grade: "colorbalance=rs=-0.06:bs=0.08:rh=0.07:bh=-0.07,eq=contrast=1.08:saturation=0.95",
        transitions: &["fade", "fadeblack"],
        transition_secs: 0.6,
        shot_secs: 3.0,
        serif_title: true,
        letterbox: true,
        ..BASE
    },
    Theme {
        name: "energetic",
        description: "Fast cuts on the beat",
        grade: "eq=contrast=1.15:saturation=1.25",
        transitions: &["wipeleft", "zoomin", "slideup", "pixelize"],
        transition_secs: 0.2,
        shot_secs: 1.1,
        uppercase_title: true,
        ..BASE
    },
    Theme {
        name: "mono",
        description: "Black and white",
        grade: "hue=s=0,eq=contrast=1.12",
        transitions: &["fade", "fadeblack"],
        serif_title: true,
        ..BASE
    },
];

pub fn by_name(name: &str) -> Option<&'static Theme> {
    THEMES.iter().find(|t| t.name.eq_ignore_ascii_case(name))
}
