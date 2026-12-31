//! Controls are specific to the active game. The menu freezes the simulation.
use super::*;

impl Games {
    pub(super) fn instructions(&self) -> &'static str {
        if matches!(self.play, Some(Play::Receive)) {
            return "Scan with your phone, pick a supported game and confirm Send. Check the system and size here, then choose Add and play. Your phone becomes Player 1. Leave the room to stop receiving.";
        }
        if matches!(self.play, Some(Play::Lobby)) {
            return "Scan with one phone. Tap Join, then pick a game. It runs here. Use Menu on this screen to pause or exit.";
        }
        if let Some((_, tip)) = self.current_example() {
            return tip;
        }
        match &self.play {
            Some(Play::Display) => {
                return "Scan on the phone or tablet that should run the game. Choose one of five arcade games or a .ch8 file you have permission to use. Keep that page open. This screen receives pixels and sends game keys. To use a second phone as the keypad, choose Invite controller from Menu once the picture appears. Exit game closes both connections.";
            }
            Some(Play::Maker(_)) => {
                return "Choose Floor, Wall, Gem, Start or Exit, then tap squares to paint. With a remote, directions move the outline and Select paints. Move below the board to choose a tool, then down again for Play test, Save, Share, Undo and Redo. Place one Start, one Exit and at least one gem with paths between them. Walk over every gem before reaching Exit. Save keeps a playable copy in My games. Share exports a level where available. Keyboard U undoes and R redoes.";
            }
            Some(Play::Nes(_)) => {
                if android_tv() {
                    return "Use a phone in Menu or pair a controller in TV settings. Press Select for the console's Select button. Games with battery saves can keep progress on this device.";
                }
                #[cfg(target_os = "tvos")]
                return "Scan a phone invitation or pair a Bluetooth controller. Use the D-pad or left stick to move, A and B for game actions, Options for Select and Menu for Start. Press Y or the Siri Remote Back button to pause. Games with battery saves can keep progress on this device.";
                #[cfg(not(target_os = "tvos"))]
                return "Use the D-pad or arrow keys to move. The bottom and right face buttons are A and B. On the keyboard use X and Z. Enter starts and Space selects. Use Y or Escape for Menu. On touch screens hold the labeled buttons. Games with battery saves can keep progress on this device.";
            }
            _ => {}
        }
        match self.index {
            0 => {
                "Connect all 16 pipes to the gold lamp. Choose a tile and press Select to rotate it a quarter turn. Teal tiles have power. Start in a corner and work inward. Your board saves after every turn."
            }
            1 => {
                "Take turns finding the eight matching pairs. Select one card, then another. A match earns a point and another turn. After a miss, let both players see the cards and press Select to pass. Most pairs wins."
            }
            2 => {
                "Solve eight sums. Choose an answer, then press Select to lock it in. Press Select again to show the result, then once more for the next sum. Each correct answer scores a point."
            }
            3 => {
                "Line up your fin with the closest open gap. Select starts or pauses. Left and Right move one lane at a time. You can also tap a lane. Every gate earns a point and makes the next gate a little faster."
            }
            4 => {
                "Clear the glass bricks. Move the paddle with Left and Right or drag it, then press Select to serve. Hit the ball near a paddle edge to aim sideways. Catch falling upgrades. Select pauses or resumes."
            }
            5 => {
                "Collect pearls without hitting your own trail. Press Select to start or pause. Choose a direction to turn. You keep moving until you turn again. Leave space for your next turn as the trail grows."
            }
            6 => {
                "Catch six stars in each of five waves. Move left or right or drag the catcher. Avoid rocks and keep your lives through the next wave. Press Select to start, pause or advance."
            }
            7 => {
                "White moves first. Select a piece, then a highlighted square. Trap the other king in check to win. To castle, move the king two squares. At promotion, choose a piece and confirm. Take turns on this device."
            }
            8 => {
                "Move diagonally forward on dark squares. Choose a piece, then a highlighted destination. You must jump when possible. Keep jumping with that piece until no capture remains. Reach the far edge to become a king. Win by leaving your rival no legal move."
            }
            9 => {
                "Pass the screen and keep your side secret. Select to reveal your pieces. Choose a unit and move one space straight, avoiding reefs. Admiral beats frigate, frigate beats cutter, cutter beats scout. A scout beats an admiral. Ties remove both. Capture the beacon to win."
            }
            BEACON => {
                "Reach the lighthouse. Tap Left or Right once to keep running. Down stops you. Select jumps. Jump against a wall to kick away. Catch a blue updraft to jump again in the air. Avoid red drones. Select after delivery starts the next course."
            }
            i if (EXTRAS..MAKER).contains(&i) => extras::TITLES[i - EXTRAS].2,
            i if (CLASSICS..PARTIES).contains(&i) => collection::help(i - CLASSICS),
            i if i == PARTIES && CONNECT => {
                "Two to four people scan the code and join on their phones. The host presses Select to start. Write a caption, then vote for another player's answer. Each vote earns one point. After five rounds the highest score wins."
            }
            i if i == PARTIES + 1 && CONNECT => {
                "Two to four people join on their phones. Select starts a round. Guess which answer most players will choose. Matching the majority earns a point. Ties reward both sides. The host advances each round."
            }
            _ => {
                "Choose a keypad key and press Select or type 0 to 9 and A to F. The program you loaded defines what each key does. Use Menu to restart."
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn level_saves_are_playable_deduplicated_and_independent_of_the_draft() {
        let mut g = Games::default();
        g.start(MAKER, false);
        g.save_level();
        g.save_level();
        assert_eq!(g.levels.len(), 1);
        assert_eq!(g.personal.len(), 1);
        assert_eq!(g.rows.len(), BUILTINS + 1);
        g.leave();
        g.start(BUILTINS, false);
        assert!(matches!(g.play,Some(Play::Maker(ref m)) if !m.editing()));
        assert!(g.draft.is_empty());
    }
    #[test]
    fn every_title_has_guidance_and_a_non_destructive_return() {
        let mut g = Games::default();
        for i in 0..BUILTINS {
            g.start(i, false);
            assert!(g.instructions().len() > 35, "{}", g.rows[i].title);
            let cursor = g.cursor;
            g.pause();
            g.pause_action(
                g.options()
                    .iter()
                    .position(|s| *s == "How to play")
                    .unwrap(),
            );
            assert!(g.guiding && g.pause.is_some());
            g.tick(12345.);
            g.pause_action(0);
            assert!(!g.guiding && g.pause.is_none());
            assert_eq!(cursor, g.cursor);
            g.leave();
        }
    }
}
