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
        grade: "eq=contrast=1.04:saturation=1.08",
        transitions: &["fade", "fade", "smoothleft"],
        ..BASE
    },
    Theme {
        name: "minimal",
        description: "Pale, airy and unhurried",
        grade: "curves=all='0/0.09 0.5/0.57 1/1',eq=saturation=0.72",
        transitions: &["fadewhite", "fade"],
        transition_secs: 0.7,
        shot_secs: 3.2,
        background: "white",
        ..BASE
    },
    Theme {
        name: "modern",
        description: "Punchy, cool shadows, sliding and covering cuts",
        grade: "curves=all='0/0 0.25/0.18 0.75/0.83 1/1',\
                colorbalance=bs=0.14:gs=0.04:rh=0.07:bh=-0.05,eq=saturation=1.15,\
                unsharp=5:5:0.8",
        transitions: &["coverleft", "slideup", "revealleft", "squeezeh", "coverup"],
        transition_secs: 0.4,
        shot_secs: 2.0,
        uppercase_title: true,
        ..BASE
    },
    Theme {
        name: "happy",
        description: "Golden, bright and bouncy",
        grade: "colorbalance=rs=0.08:rm=0.13:gm=0.04:bm=-0.12:bh=-0.09,\
                eq=brightness=0.04:contrast=1.05:saturation=1.45",
        transitions: &["circleopen", "slideup", "radial", "horzopen"],
        transition_secs: 0.4,
        shot_secs: 1.9,
        title_color: "0xFFE45C",
        ..BASE
    },
    Theme {
        name: "neon",
        description: "80s pink and teal glow",
        grade: "colorbalance=rs=-0.08:bs=0.22:rh=0.2:gh=-0.08:bh=0.12,\
                eq=contrast=1.12:saturation=1.4,rgbashift=rh=3:bh=-3,format=gbrp,\
                split[g1][g2];[g2]gblur=sigma=12[g3];\
                [g3][g1]blend=all_mode=screen:all_opacity=0.3",
        transitions: &["hlwind", "diagtl", "distance", "vuslice"],
        transition_secs: 0.45,
        shot_secs: 2.2,
        title_color: "0xFF5CC8",
        uppercase_title: true,
        ..BASE
    },
    Theme {
        name: "dreamy",
        description: "Soft glow and slow dissolves",
        grade: "eq=brightness=0.02:saturation=1.1,format=gbrp,\
                split[g1][g2];[g2]gblur=sigma=16[g3];\
                [g3][g1]blend=all_mode=screen:all_opacity=0.45",
        transitions: &["dissolve", "hblur", "circleclose"],
        transition_secs: 0.8,
        shot_secs: 3.0,
        serif_title: true,
        ..BASE
    },
    Theme {
        name: "dark",
        description: "Moody, contrasty, slow fades through black",
        grade: "eq=brightness=-0.07:contrast=1.25:saturation=0.65,colorbalance=bs=0.12,\
                vignette=PI/3.5",
        transitions: &["fadeblack", "fadegrays"],
        transition_secs: 0.7,
        shot_secs: 2.8,
        uppercase_title: true,
        ..BASE
    },
    Theme {
        name: "vintage",
        description: "Faded film with grain",
        grade: "curves=preset=vintage,eq=saturation=0.75,colorbalance=rm=0.08:bm=-0.08,\
                noise=alls=16:allf=t,vignette=PI/4",
        transitions: &["fade", "dissolve", "wipetl"],
        transition_secs: 0.6,
        shot_secs: 2.6,
        title_color: "0xF3E3C3",
        serif_title: true,
        ..BASE
    },
    Theme {
        name: "cinematic",
        description: "Teal and orange with letterbox bars",
        grade: "colorbalance=rs=-0.15:bs=0.18:rh=0.16:bh=-0.16,\
                eq=contrast=1.12:saturation=0.92,vignette=PI/5",
        transitions: &["fade", "fadeblack", "vertopen"],
        transition_secs: 0.7,
        shot_secs: 3.0,
        serif_title: true,
        letterbox: true,
        ..BASE
    },
    Theme {
        name: "energetic",
        description: "Vivid, fast cuts on the beat",
        grade: "eq=contrast=1.2:saturation=1.55,unsharp=5:5:1.0",
        transitions: &["zoomin", "fadewhite", "hlslice", "slideup", "pixelize"],
        transition_secs: 0.25,
        shot_secs: 1.1,
        uppercase_title: true,
        ..BASE
    },
    Theme {
        name: "mono",
        description: "Deep black and white",
        grade: "hue=s=0,curves=all='0/0 0.3/0.2 0.7/0.82 1/1'",
        transitions: &["fade", "fadeblack", "circleopen"],
        serif_title: true,
        ..BASE
    },
];

pub fn by_name(name: &str) -> Option<&'static Theme> {
    THEMES.iter().find(|t| t.name.eq_ignore_ascii_case(name))
}
