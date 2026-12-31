//! Doing what somebody would do.

use crate::support::{folder, hasty, on, on_with, why};
use openrunic_browser_tests::{Failure, Page, button, exactly, field, selector, text};
use std::fs;

#[test]
fn a_button_is_pressed_wherever_on_the_page_it_is() {
    let markup = "<div style='height:3000px'></div><button onclick=\"this.textContent='Booked'\">Book</button>";
    on(markup, |page| {
        page.press(&button("Book")).unwrap();
        page.sees(&button("Booked")).unwrap();
    });
}

#[test]
fn a_press_waits_until_the_button_rests_and_can_be_used() {
    let markup = "<style>button{animation:in .5s}@keyframes in{from{margin-left:600px}}</style>
        <button id=b disabled onclick='b.textContent=getComputedStyle(b).marginLeft'>Book</button>
        <script>setTimeout(()=>b.disabled=false,200)</script>";
    on(markup, |page| {
        page.press(&button("Book")).unwrap();
        page.sees(&button("0px")).unwrap();
    });
}

#[test]
fn nothing_is_pressed_that_somebody_could_not_press() {
    let markup = "<style>#over{position:fixed;inset:0 0 50% 0}</style>
        <button onclick='this.remove()'>Under</button><button disabled>Off</button>
        <div id=over class=or-modal onclick='this.remove()'>A dialog</div>";
    on_with(markup, hasty(), |page| {
        assert_eq!(
            why(page.press(&button("Under"))),
            "press button \"Under\": <div id=\"over\" class=\"or-modal\" onclick=\"this.remove()\">\
             </div> lies over it"
        );
        assert_eq!(
            why(page.press(&button("Off"))),
            "press button \"Off\": it is disabled"
        );
        assert_eq!(page.count(&selector("button,#over")).unwrap(), 3);
    });
}

#[test]
fn what_stays_in_place_while_the_page_moves_is_got_out_of_the_way() {
    let markup = "<style>nav{position:fixed;inset:auto 0 0 0;height:120px;background:#eee}</style>
        <div style='height:1000px'></div><button onclick='this.remove()'>Book</button>
        <div style='height:1000px'></div><nav>Bar</nav>";
    on(markup, |page| {
        page.press(&button("Book")).unwrap();
        page.does_not_see(&button("Book")).unwrap();
    });
}

#[test]
fn what_is_filled_in_takes_the_place_of_what_was_there() {
    let markup = "<label>Amount <input value='12.00'></label><label>Born on <input type=date></label>
        <label>At <input type=time></label><label>Note <textarea>Old</textarea></label>
        <div role=textbox aria-label=Plan contenteditable>Old</div><label>Off <input disabled></label>";
    on_with(markup, hasty(), |page| {
        for (label, words) in [
            ("Amount", "38.00"),
            ("Born on", "2026-08-12"),
            ("At", "09:30"),
            ("Note", "Two\nlines"),
            ("Amount", ""),
        ] {
            page.fill(&field(label), words).unwrap();
            assert_eq!(page.property_of(&field(label), "value").unwrap(), words);
        }
        page.fill(&field("Plan"), "Come back in May").unwrap();
        assert_eq!(page.text_of(&field("Plan")).unwrap(), "Come back in May");
        assert_eq!(
            why(page.fill(&field("Off"), "x")),
            "fill field \"Off\" with \"x\": it is disabled"
        );
    });
}

#[test]
fn a_page_hears_of_what_was_filled_in_and_chosen() {
    let markup =
        "<input type=date aria-label=Day><select aria-label=Room><option>1<option>2</select>
        <input aria-label=Name><p id=p></p><script>
        for(const kind of ['input','change'])addEventListener(kind,event=>
            p.textContent+=`${event.target.ariaLabel} ${kind} ${event.target.value};`)</script>";
    on(markup, |page| {
        page.fill(&field("Day"), "2026-08-12").unwrap();
        page.choose(&field("Room"), "2").unwrap();
        page.fill(&field("Name"), "Tess").unwrap();
        let heard = "Day input 2026-08-12;Day change 2026-08-12;Room input 2;Room change 2;Name input \
                     Tess;";
        page.says(&selector("p"), exactly(heard)).unwrap();
    });
}

#[test]
fn an_option_is_chosen_by_what_it_says_or_by_where_it_is() {
    let markup = "<select aria-label=Room><option>None<option>Room 1<option>Room 10
        <option disabled>Room 2<optgroup label=Closed disabled><option>Room 3</select>";
    on_with(markup, hasty(), |page| {
        let room = field("Room");
        let chosen = |page: &mut Page<'_>| page.property_of(&room, "selectedIndex").unwrap();
        page.choose(&field("Room"), "10").unwrap();
        assert_eq!(chosen(page), 2);
        page.choose(&field("Room"), exactly("Room 1")).unwrap();
        assert_eq!(chosen(page), 1);
        assert_eq!(page.choose_at(&field("Room"), 0).unwrap(), "None");
        assert_eq!(chosen(page), 0);
        for (option, how_many) in [("Room 1", 2), ("Room 2", 0), ("Room 3", 0)] {
            assert_eq!(
                why(page.choose(&field("Room"), option)),
                format!(
                    "choose \"{option}\" in field \"Room\": {how_many} of its options are like that. What \
                     can be chosen: None, Room 1, Room 10"
                )
            );
        }
        for (at, why_not) in [
            (3, "it cannot be chosen"),
            (4, "it cannot be chosen"),
            (5, "it has 5 options"),
        ] {
            assert_eq!(
                why(page.choose_at(&field("Room"), at)),
                format!("choose option {at} of field \"Room\": {why_not}")
            );
        }
        assert_eq!(chosen(page), 0);
    });
}

#[test]
fn keys_do_what_they_do_under_a_finger() {
    let markup = "<form onsubmit='p.textContent+=\"sent;\";return false'><input aria-label=First>
        <input aria-label=Second><button>Send</button></form><button onclick='p.textContent+=\"pressed;\"'>Book</button>
        <p id=p></p><script>addEventListener('keydown',event=>{
            if(event.ctrlKey||event.metaKey||event.key=='Escape')
                p.textContent+=[event.ctrlKey?'Control+':'',event.key,' ',event.code,';'].join('')})
        </script>";
    on(markup, |page| {
        page.focus(&field("Second")).unwrap();
        page.type_text("Tess 7").unwrap();
        assert_eq!(
            page.property_of(&field("Second"), "value").unwrap(),
            "Tess 7"
        );
        page.press_key("Shift+Tab").unwrap();
        page.press_key("a").unwrap();
        assert_eq!(page.property_of(&field("First"), "value").unwrap(), "a");
        for keys in ["Enter", "Control+k", "Control+7", "Escape"] {
            page.press_key(keys).unwrap();
        }
        // A command writes nothing.
        assert_eq!(page.property_of(&field("First"), "value").unwrap(), "a");
        page.focus(&button("Book")).unwrap();
        page.press_key("Space").unwrap();
        let heard = "sent;Control+k KeyK;Control+7 Digit7;Escape Escape;pressed;";
        page.says(&selector("p"), exactly(heard)).unwrap();
        for keys in ["Hyper+k", "F99"] {
            let failure = page.press_key(keys).unwrap_err();
            let name = keys.trim_end_matches("+k");
            let why = format!("there is no key called {name}");
            assert_eq!(failure, Failure::CouldNotRun(why));
        }
    });
}

#[test]
fn a_file_is_handed_over() {
    let markup = "<input type=file aria-label=Letter
        onchange='files[0].text().then(words=>p.textContent=files[0].name+\": \"+words)'><p id=p></p>";
    let file = folder("upload").join("letter.txt");
    fs::write(&file, "Dear Tess").unwrap();
    on(markup, |page| {
        page.upload(&selector("input"), &file).unwrap();
        page.sees(&text("letter.txt: Dear Tess")).unwrap();
    });
}

#[test]
fn a_box_is_moved_under_the_wheel() {
    let markup = "<div style='width:200px;height:100px;overflow:auto'>
        <div style='width:900px;height:900px'>Wide</div></div>";
    on(markup, |page| {
        let outer = selector("body>div");
        page.scroll(&outer, 300.0, 40.0).unwrap();
        page.wait_until("have moved", |page| {
            Ok(page.property_of(&outer, "scrollLeft")? == 300
                && page.property_of(&outer, "scrollTop")? == 40)
        })
        .unwrap();
    });
}

#[test]
fn other_markup_is_put_under_the_stylesheet_of_a_page() {
    let markup = "<style>.a{padding:9px}main{transition:all 5s !important}</style>\
        <main>Before</main>";
    on(markup, |page| {
        page.replace(&selector("main"), "<main class=a>After</main>")
            .unwrap();
        assert_eq!(
            page.style_of(&selector("main"), "padding-top").unwrap(),
            "9px"
        );
        // It is so at once, also where the stylesheet would take its time.
        page.set_width(&selector("main"), 220).unwrap();
        assert_eq!(page.style_of(&selector("main"), "width").unwrap(), "220px");
    });
}
