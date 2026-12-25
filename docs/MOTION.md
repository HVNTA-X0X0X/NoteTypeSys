# Motion

Movement shows where something came from, that a press was noticed, or what changed. If it does none of these, leave it out. The code is in `src/ui/motion.rs`.

## Should it move?

| How often it is seen | |
| :--- | :--- |
| All the time: writing, undo, switching tools or tabs, anything by keyboard | No |
| Often: pointing at things, moving through lists | A change of colour, 120 ms at most |
| Now and then: menus, panels, messages | Yes, short |
| Rarely: the first start, empty screens | May be playful |

## Curves

| Name | For |
| :--- | :--- |
| `EASE_OUT` | Coming, going and presses |
| `EASE_IN_OUT` | Moving from one place to another |
| `DRAWER` | Sheets |
| `EASE` | Colours |

- Never start slowly: it feels like a delay.
- A press takes 80 to 160 ms, a menu 100 to 200. Little takes more than 300.
- Going is quicker than coming, and takes the same way back.
- Nothing grows out of a point.

## Touch

- While a finger or pen is down, things follow it exactly.
- On release, the speed carries on: a flick glides, a zoom past its limit springs back.
- At an edge the resistance grows. There is no hard stop.
- A new touch stops any movement at once.

## Feedback

A control reacts when it is pressed, not when it is let go, by shrinking slightly. With touch there are no effects for pointing, and targets are at least 40 points.

## Interruptions

`tween` and `spring_to` always start from what is on the screen. Closing a panel while it opens never jumps.

## Less motion

If Windows has animations turned off, or the user chooses less motion, things fade for up to 120 ms instead of moving. Every new animation has to respect `motion::reduced`.

## Cost

Move and fade finished drawings; do not lay them out again in each frame. When a movement ends, drawing ends too.
