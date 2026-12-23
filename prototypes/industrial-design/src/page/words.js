// The words on the page. Facts about sizes come from the models themselves, never from here.
export const DIRECTIONS = {
  plate: {
    line: 'One sheet of grey aluminium, bent once.',
    idea: [
      'The front of the metal lies almost flat under your hands. The back leans towards your eyes and holds the screen. One bend does both jobs, and it runs on in the same place across all three boxes.',
      'The wheel is a turned disc in a ribbed ring. The ring stands clear of the plate, so you can push it from the side with a finger.',
      'Two big round keys, Cue and Play, sit at the front left, where they are on the decks in most clubs. Someone who learned there finds them without looking.',
    ],
    price: 'The plate is 7 mm thick, bent, machined and then coated. That is one expensive part for each box, and a mistake means a new plate. A bend that lines up across three boxes also has to be made very exactly. And you can’t read dark words on grey metal in a dark club. White words on graphite are better there.',
    made: [
      ['Top', 'Aluminium, 7 mm, cut, bent and made matte. The grey is anodised: a hard thin skin grown on the metal itself'],
      ['Body', 'Dark folded steel or printed plastic, set back 9 mm so the metal seems to float'],
      ['Wheel', 'Aluminium, cut while it spins (this is called turning). The fine circles it leaves make it shine'],
      ['Keys', 'Aluminium caps with a small hollow for the finger'],
      ['Knobs', 'Black plastic with ribs. The important ones have a metal top'],
      ['Words', 'Hanken Grotesk, printed or engraved, written like normal words'],
      ['Lights', 'Amber for Cue and loops, green only for Play, warm white for a function that is on'],
    ],
  },
  kit: {
    line: 'One small box, built three times from flat parts.',
    idea: [
      'Two side plates give the shape. Everything between them is a flat sheet with straight cuts, held by screws you can see and undo. To change where the buttons are, you change one flat sheet and the board with the switches under it. The rest stays.',
      'Every control takes whole squares of a 24 mm grid, and the grid runs on through the three boxes. Small crosses in the metal show it. One strip of dark glass at the back holds both screens and the level lights.',
      'Colour tells you what a control does. Red is what the room hears: Play and the volumes. Blue is for getting ready: Cue and the headphones. Yellow is for loops and effects. The players are mirrored, with the wheels outside, so your hands stay near the mixer.',
    ],
    price: 'The box is small, so things get smaller too. The volume sliders move only 45 mm. The wheel is only 124 mm across. You reach over it to move the tempo slider, which has only 60 mm, and your arm can touch the wheel on the way. The boxes are mirrored, so a player made for the left can’t stand on the right.',
    made: [
      ['Sheets', 'Aluminium, 2 mm, cut by laser, then painted or left bare'],
      ['Sides', 'Aluminium plates, 4 mm, with a rounded edge'],
      ['Strip', 'Clear acrylic (a hard plastic that looks like glass), 3 mm, painted black behind'],
      ['Wheel', 'A flat turned aluminium disc with a rubber ring around it'],
      ['Keys', 'Printed plastic caps on low keyboard switches you can buy'],
      ['Words', 'Barlow Semi Condensed, printed on the paint'],
      ['Lights', 'Blue around Cue, yellow for loops and effects, warm white for a function that is on'],
    ],
  },
  disc: {
    line: 'A heavy metal disc that turns with the music.',
    idea: [
      'The disc lies on top of the box and shines. The box under it is low and dark, and disappears. While a track plays, a motor turns the disc, like a record. You see that the music moves, and you stop it with your hand.',
      'On the players, the four round controls sit in the four corners, and each corner of the box is a quarter circle around its control. Cue is at the front left, Play at the front right, Loop and Browse at the back. Your hand finds them by feeling for the corner.',
      'The screen is a thin blade on a hinge, a joint like the one of a laptop. You tilt it until the light no longer shines in it. The mixer has the same blade for its level lights, so three pieces of glass stand in one line.',
    ],
    price: 'This one asks the most from us. A motor that turns quietly, feels like a record and stops under a finger is a project of its own. The long low screen shows a beautiful waveform, but only about six tracks in a list. A blade that stands free can also break when you carry the box.',
    made: [
      ['Disc', 'Turned aluminium, 13 mm thick. If it is solid it weighs about 1.6 kg'],
      ['Top', 'Aluminium, 5 mm, coated dark. The bright edge is cut afterwards, through the coating'],
      ['Body', 'A tray of printed plastic'],
      ['Screen', 'A thin aluminium frame with the glass glued in, on a hinge that stays where you leave it'],
      ['Round keys', 'Turned aluminium, with a ring of light around them'],
      ['Words', 'B612, a letter made for the screens in aircraft'],
      ['Lights', 'Amber for Cue and loops, green only for Play, warm white for a function that is on'],
    ],
  },
}

export const ADVICE = {
  title: 'What I would do: Plate, but build Kit first',
  text: [
    'I would aim for Plate as the finished decks. It has the only screen with room for a real list of tracks, a wheel close to the size in clubs, a long tempo slider, and Cue and Play where every DJ looks for them. It is also closest to the matte grey aluminium you like.',
    'Its weak point is that a bent plate of 7 mm can’t be changed. So I would build the rough box of chapter 8 the way Kit is made: flat sheets, screws and a grid. When a button is in the wrong place, you cut a new sheet and move a few wires. After a week of playing you know the layout. Only then is the plate worth its price.',
    'From Disc I would borrow one test for chapter 7: a heavy disc on a good ball bearing (the part it turns on), first without a motor. If the weight alone feels good, you get most of the fun without the hardest part.',
  ],
}

/** The numbers above these rows come from the models. */
export const COMPARE = [
  ['Screen', 'Part of the metal. It leans back 21°', 'Behind a strip of glass. It leans 30°', 'Free on a hinge. It stands at 60°, and you tilt it'],
  ['Cue and Play', 'Both at the front left, Play in front', 'Side by side at the front, next to the mixer', 'Cue front left, Play front right'],
  ['Loop', 'Four keys. In and Out also halve and double', 'A knob, turned to halve or double, and three keys', 'A round key in the corner and three small ones. In and Out also halve and double'],
  ['Tempo slider', '100 mm, right of the wheel', '60 mm, behind the wheel, from left to right', '100 mm, right of the disc'],
  ['Volume sliders', '60 mm', '45 mm', '100 mm'],
  ['Equaliser', 'Knobs', 'Small sliders', 'Knobs'],
  ['Two players', 'The same', 'Mirrored, wheels outside', 'The same'],
  ['Does the wheel turn by itself?', 'No', 'No', 'Yes, it needs a motor'],
  ['Hardest part to make', 'The bent plate', 'Many small parts that must line up', 'The motor and the hinge'],
  ['Changing the layout later', 'A new bent plate', 'A new flat sheet and a new board', 'A new machined top'],
]

export const CHOICES = [
  ['Which idea speaks to you?', 'One direction, or a mix. For example the body of Plate with the disc of Disc, or Plate with the loop knob of Kit. My advice is Plate at the end and the way of building of Kit first.'],
  ['Where do Cue and Play go?', 'At the front left, as in clubs (Plate). Side by side next to the mixer, so your hands stay near the middle (Kit). Or in two corners, so you never confuse them (Disc). I would keep the club place, because you may also play on other people’s decks.'],
  ['A loop knob or loop keys?', 'A knob is quicker and more fun for halving and doubling. Keys are easier to hit exactly on the beat. In, Out and Exit are keys in all three. I would try a knob for the length. I think there is room for it on Plate too, but I haven’t drawn that.'],
  ['What shape is the screen, and how does it stand?', 'A normal 8 inch screen shows a waveform and a list of about ten tracks. A long strip looks good behind the wheel, but its list has room for only about six tracks. This one depends on how you search for music, so the screen design should answer it first.'],
  ['Two identical players, or mirrored ones?', 'Identical: you learn one layout, and either box can stand anywhere. Mirrored: it looks better and your hands meet in the middle. I would make them identical.'],
  ['How big is the wheel?', '124, 190 or 238 mm. Bigger is easier to scratch and nudge with, but it decides the size of the whole box. Cut three discs from cardboard and lay your hand on them.'],
  ['Should the wheel turn by itself?', 'It looks great and shows that the track plays. It also needs a motor, more power and a lot of testing. I would decide after the first simple wheel in chapter 7.'],
  ['Where does the USB stick go?', 'On top, where you see it (Plate and Kit). Or in the front wall, where nothing can fall into it, but where you can knock against the stick (Disc).'],
  ['Which colour?', 'Each direction has two or three. You can switch them under the model. Press “Dark room” too: light words on a dark box are much easier to read there.'],
]

/** Shown beside the direction buttons while some are still being drawn. */
export const SOON = ''
export const FONTS = 'Hanken Grotesk, Barlow Semi Condensed and B612'
