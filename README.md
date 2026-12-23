<p align="center"><a href="https://asciiverse.sh"><img src="https://asciiverse.sh/img/logo.png" alt="Asciiverse: where text comes alive" width="396"></a></p>

> Part of [Asciiverse](https://asciiverse.sh), a free collection of over 400 terminal games and programs, old and new, installed and launched by one small client, [av](https://asciiverse.sh/get-av.html).

# Sleighride

**SECOND DAY OF CHRISTMAS. SANTA'S ASLEEP. THE ELVES HAVE FOUND THE KEYS.**

Santa is snoring by the workshop fire, and his helpers have taken everything
with runners for a joyride: the big sleigh, the reindeer, the snowmobile, a
toboggan, racing skis, the straw Yule goat and Befana's broomstick. Race them
round ten courses of ice, eggnog, candy canes and gingerbread, drift until
your sparks burn aurora, fly off the kickers, and mind the penguins. From lap
two Santa comes after the leader in the snowplough, and he is not happy.
When his headlights turn red, swerve: he can't brake. Or drop a present behind
you; he always stops for a present. Can you win without getting caught?

## The cups

- **The Ice Cup**: Frozen Lake, Thin Ice, The Fjord, The Glacier
- **The Sugar Cup**: Eggnogg, Candy Cane Forest, Gingerbread Village
- **The Homeward Cup**: The Birch Wood, The Night Market, The Workshop

Everyone scores in every race (10, 8, 6, 5, 4, 3, 2, 1); the most points
after the last one wins the cup, and Santa's opinion of it. Or pick any
course for a single race.

## Play

With [av](https://asciiverse.sh), the Asciiverse client:

```
av install sleighride
av play sleighride
```

To build it yourself: `cargo run --release`.

### Together

Up to eight players on the same network. On the title page, Left or Right
switches from playing alone to together; then one hosts and the others pick
that race from the list. The host chooses a cup or a single course, everyone
chooses a racer, and the computer drives the rest. Leave and come back
between races under the same name and your racer and its points are waiting.
From the command line: `--host`, `--join`, and `--name NAME` for what the
others call you.

## Keys

| Key | |
|---|---|
| Left / Right, A / D | steer |
| Up, W | gas |
| Down, S | brake, reverse |
| Space or Shift, held while steering | drift |
| X, E or Ctrl | use your item; with brake held, drop a present behind you |
| P / R / Esc | pause / restart / back |
| F1 or H | help |
| F8 / M | sound / music on or off |

Gamepad: stick or d-pad steers, A gas, B brake, right shoulder drift, X, Y
or left shoulder item. Pads missing from SDL's mapping database work with
`SLEIGHRIDE_ANY_PAD=1`. On terminals without the kitty keyboard protocol, Up
latches the gas on, Down turns it off, and Space toggles a drift.

## Options

`sleighride --help` lists them: `--race`, `--course N`, `--as NAME`, `--mute`,
`--christmas WHEN`, `--host`, `--join [ID]`, `--name NAME`.

From 1 December to Twelfth Night (6 January) carols join the music: Jingle
Bells, Deck the Hall, God Rest You Merry and Good King Wenceslas in the
races, Stille Nacht, The Holly and the Ivy and Vom Himmel hoch on the
menus, taking turns with the game's own tunes. All year Tchaikovsky's
March of the Wooden Soldiers races too. `--christmas always` or `never`
overrides the calendar. Every carol is a public-domain melody arranged for
the game (`asciiverse/carols/SOURCES.md`).

The best lap and best race on each course are kept, with who set them, and
shown on the course page, and so is your best place in each cup. They live with your last racer, course, rivals and
sound settings in `~/.local/state/sleighride/save` (macOS:
`~/Library/Application Support/sleighride`, Windows:
`%LocalAppData%\sleighride`); `SLEIGHRIDE_STATE` names another folder.

Session log for bug reports: `RUST_LOG=sleighride=debug sleighride 2>sleighride.log`

## Credits

The folklore (Julbocken, La Befana, the Yule Cat, the Yule Lads, Ded Moroz
and Snegurochka) is public-domain Christmas tradition. Networking uses
[iroh](https://iroh.computer).

## Licence

GNU General Public License, version 3 or (at your option) any later
version; see [LICENSE](LICENSE).
