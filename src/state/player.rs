use super::common::{BoundingBox, Dir, Health, Pos, TILE_SIZE};
use super::draw::{DrawList, Sprite};
use super::game_state::InputState;
use super::map_like::MapLike;
use super::particles::{Effect, LANDING_DUST_MIN_VY};
use crate::physics::{EPS, check_and_snap_hang, check_and_snap_platforms, integrate_kinematic};
use crate::sound_handler::Sound;
use crate::state::animation_handler::{AnimationConfig, AnimationConfigResult, AnimationHandler};
use crate::state::item::{Item, ItemType};
use crate::state::update_ctx::UpdateCtx;

#[derive(Debug)]
pub enum PlayerState {
    Normal,
    // TODO: Swinging should be an optional part of Player struct so swinging can happen while on ladder etc.
    Swinging { total_frames: u32, frames_left: u32 },
    Hanging { pos: Pos },
    OnLadder,
    Dead,
}

/// Enemies and projectiles hurt the player only when they reach this far
/// (1 px) inside the player's box. See also `ENEMY_DAMAGE_INSET`.
pub const PLAYER_HURTBOX_INSET: f32 = 1.0 / 16.0;

/// How many ticks a swing lasts.
pub const SWING_TICKS: u32 = 12;

/// A dropped item (Down + swing on the ground) starts where it is drawn on
/// the player (`Player::held_item_pos`) and gets this little push forward
/// (tiles/tick). It keeps it while falling to the ground (no air friction)
/// and stops on landing (ground friction zeroes anything under 0.03), so it
/// ends up a few pixels ahead of where it was held. Keep it below
/// `ITEM_FLYING_MIN_VX` (0.05), or the drop knocks other items.
pub const DROP_FORWARD_VX: f32 = 0.02;

/// Where (pixels behind the player's front edge) the carried item's back edge
/// (the edge nearest the player) is, the same for every item, so it looks held
/// in the hands (which are at the front of the body) and every item goes over
/// a ledge at about the same spot when dropped. Wider items stick out further
/// in front: a small stone (5 px) 2 px, a large stone or a crate (8 px) 5 px.
/// Facing a wall, the item overlaps the wall by that much (drawing only; a
/// drop steps back out of the wall, see `Player::drop_position`).
pub const HELD_ITEM_BACK_PX: f32 = 3.0;

/// Where (pixels below the player's top) the carried item's bottom is, the
/// same line for every item, so a small stone and a crate are held at the
/// same height. 8 puts the tallest item, the crate (10 px), 2 px above the
/// player's top.
pub const HELD_ITEM_BOTTOM_PX: f32 = 8.0;

/// How far (tiles) a dropped item is moved towards the player's middle at a
/// time when where it is held overlaps a wall: one pixel.
const DROP_STEP: f32 = 1.0 / TILE_SIZE;

/// How far (tiles) the player's feet may be above or below a ledge's top and
/// still step off a ladder onto it sideways. A ladder that goes one tile
/// above the floor stops the climb with the feet 3-4 px above it.
const LADDER_STEP_OFF: f32 = 6.0 / TILE_SIZE;

/// How fast (tiles/tick) the player steps to the door's middle when walking
/// into it: about a walking pace (`max_speed` is 0.06).
const DOOR_WALK_SPEED: f32 = 0.05;

pub struct SwingState {
    pub pivot: Pos,
    pub end: Pos,
    pub angle_rad: f32,
    pub length: f32,
}

pub struct Player {
    pub bb: BoundingBox,
    pub health: Health,
    pub immunity_frames: u32,
    /// The player is frozen after landing a hit (see `HITSTOP_TICKS`); `Game`
    /// skips the update meanwhile.
    pub hitstop_ticks: u32,
    /// Ticks since the player was last hurt (0 on that tick), `None` if never.
    /// `Game` advances it; the HUD and the screen shake use it.
    pub ticks_since_hurt: Option<u32>,
    /// The current swing clinked off an enemy's armor (so it clinks once).
    pub swing_was_blocked: bool,
    /// Counts the swings: the current swing's number. A swing hits each
    /// enemy at most once (`HitFeedback::hit_by_swing`).
    pub swing_count: u32,
    on_ground: bool,
    safe_edge_frames: u32,
    /// Set when the player leaves a ladder by jumping or stepping off, so the
    /// Up or Down still held doesn't grab the ladder again at once.
    ladder_grab_blocked: bool,
    /// Walking into the exit door, back to the camera (see
    /// `Player::walk_into_door`). Enemies can't hurt the player meanwhile.
    entering_door: bool,
    state: PlayerState,
    max_speed: f32,
    max_jump_frames: u32,
    pub dir: Dir,
    animation_handler: AnimationHandler<PlayerAnimationState>,
    item: Option<Item>,
}

#[derive(PartialEq)]
enum PlayerAnimationState {
    Walking,
    Standing,
    JumpingSide,
    JumpingDown,
    Laddering,
    Hanging,
    Dying,
    Crouching,
    WalkingAway,
}

impl AnimationConfig for PlayerAnimationState {
    fn get_config(&self) -> AnimationConfigResult {
        match self {
            PlayerAnimationState::Walking => AnimationConfigResult::new(0, 7, 8),
            PlayerAnimationState::Standing => AnimationConfigResult::new(8, 9, 80),
            PlayerAnimationState::JumpingSide => AnimationConfigResult::new(10, 10, 15),
            PlayerAnimationState::JumpingDown => AnimationConfigResult::new(11, 11, 15),
            PlayerAnimationState::Laddering => AnimationConfigResult::new(12, 15, 10),
            PlayerAnimationState::Hanging => AnimationConfigResult::new(16, 16, 5),
            PlayerAnimationState::Dying => AnimationConfigResult::new_no_loop(17, 20, 10),
            PlayerAnimationState::Crouching => AnimationConfigResult::new(22, 22, 10),
            PlayerAnimationState::WalkingAway => AnimationConfigResult::new(23, 26, 5),
        }
    }
}

pub enum PlayerUpdateResult {
    AddItem { item: Item },
    PickUpItem,
    Effect(Effect),
}

impl Player {
    pub fn new(x: f32, y: f32) -> Self {
        Player {
            bb: BoundingBox {
                x,
                y,
                w: 9.0 / 16.0,
                h: 13.0 / 16.0,
                vx: 0.0,
                vy: 0.0,
            },
            health: Health { current: 4, max: 4 },
            immunity_frames: 0,
            hitstop_ticks: 0,
            swing_was_blocked: false,
            swing_count: 0,
            ticks_since_hurt: None,
            on_ground: false,
            safe_edge_frames: 0,
            ladder_grab_blocked: false,
            entering_door: false,
            state: PlayerState::Normal,
            max_speed: 0.06,
            max_jump_frames: 0,
            dir: Dir::Right,
            animation_handler: AnimationHandler::new(PlayerAnimationState::Standing),
            // item: None,
            item: Some(Item::new(0.0, 0.0, ItemType::Box)),
        }
    }

    pub fn state(&self) -> &PlayerState {
        &self.state
    }

    /// Puts the player at `(x, y)` on a new floor, standing still. Health and
    /// the carried item stay.
    pub fn enter_floor_at(&mut self, x: f32, y: f32) {
        self.bb.x = x;
        self.bb.y = y;
        self.bb.vx = 0.0;
        self.bb.vy = 0.0;
        self.on_ground = false;
        self.safe_edge_frames = 0;
        self.max_jump_frames = 0;
        self.ladder_grab_blocked = false;
        self.entering_door = false;
        self.animation_handler
            .set_state(PlayerAnimationState::Standing);
        if !matches!(self.state, PlayerState::Dead) {
            self.state = PlayerState::Normal;
        }
    }

    /// One tick of walking into a door whose middle is at `door_center_x`:
    /// the player turns their back to the camera and steps towards the
    /// middle, then keeps stepping on the spot. Input isn't read.
    pub fn walk_into_door(&mut self, door_center_x: f32) {
        self.entering_door = true;
        self.hitstop_ticks = 0;
        self.bb.vx = 0.0;
        self.bb.vy = 0.0;
        let step = door_center_x - self.bb.get_center().x;
        self.bb.x += step.clamp(-DOOR_WALK_SPEED, DOOR_WALK_SPEED);
        self.immunity_frames = self.immunity_frames.saturating_sub(1);
        self.animation_handler
            .set_state(PlayerAnimationState::WalkingAway);
        self.animation_handler.increment_frame();
    }

    pub fn is_entering_door(&self) -> bool {
        self.entering_door
    }

    /// The part of the player that enemies and projectiles can hurt.
    pub fn hurtbox(&self) -> BoundingBox {
        self.bb.inset(PLAYER_HURTBOX_INSET)
    }

    pub fn is_on_ground(&self) -> bool {
        self.on_ground
    }

    /// The item the player is carrying, if any.
    pub fn item(&self) -> Option<&Item> {
        self.item.as_ref()
    }

    /// Where the carried `item` is drawn (its top-left): in front of the
    /// player, its back edge `HELD_ITEM_BACK_PX` behind the player's front
    /// edge (mirrored, so it looks the same either way), its bottom `HELD_ITEM_BOTTOM_PX` below the player's top, and two
    /// pixels lower while crouching.
    fn held_item_pos(&self, item: &Item) -> (f32, f32) {
        let crouch_offset_y =
            if self.animation_handler.current_state() == &PlayerAnimationState::Crouching {
                2.0 / TILE_SIZE
            } else {
                0.0
            };
        let back = HELD_ITEM_BACK_PX / TILE_SIZE;
        let x = match self.dir {
            Dir::Left => self.bb.x + back - item.bb().w,
            Dir::Right => self.bb.x + self.bb.w - back,
        };
        let y = self.bb.y + HELD_ITEM_BOTTOM_PX / TILE_SIZE - item.bb().h + crouch_offset_y;
        (x, y)
    }

    /// Where a dropped `item` starts (its top-left): where it was held
    /// (`held_item_pos`), so it doesn't jump. Facing a wall that overlaps the
    /// wall (the item sticks out up to 5 px in front), so it moves
    /// back towards the player's middle a pixel at a time until it is out of
    /// the wall. If nothing helps, it stays where it was held. (No ceiling
    /// check: the player stands on a tile edge, so a ceiling is at least 3 px
    /// above their top, and the crate, the tallest item, sticks out only 2 px above
    /// them.)
    fn drop_position(&self, item: &Item, map: &dyn MapLike) -> (f32, f32) {
        let (w, h) = (item.bb().w, item.bb().h);
        let (x, y) = self.held_item_pos(item);
        let step = if x + w / 2.0 < self.bb.get_center().x {
            DROP_STEP
        } else {
            -DROP_STEP
        };
        let steps = (self.bb.w / DROP_STEP).ceil() as i32;
        (0..=steps)
            .map(|i| x + step * i as f32)
            .find(|&x| !map.overlaps_solid(x, y, w, h))
            .map_or((x, y), |x| (x, y))
    }

    /// The box of the carried item where it is drawn, if any (it blocks
    /// enemy shots, see `Game::update`).
    pub fn held_item_box(&self) -> Option<BoundingBox> {
        let item = self.item.as_ref()?;
        let (x, y) = self.held_item_pos(item);
        Some(BoundingBox {
            x,
            y,
            w: item.bb().w,
            h: item.bb().h,
            vx: 0.0,
            vy: 0.0,
        })
    }

    /// Takes the carried item out of the player's hands.
    pub fn take_item(&mut self) -> Option<Item> {
        self.item.take()
    }

    /// Empties the player's hands (for setting up games).
    pub fn clear_item(&mut self) {
        self.item = None;
    }

    pub fn set_item(&mut self, item: Item) {
        self.item = Some(item);
    }

    pub fn draw(&self, out: &mut DrawList) {
        // Blinks while immune after being hurt.
        let alpha = if self.immunity_frames > 0 {
            ((self.immunity_frames / 10) % 2) as f32
        } else {
            1.0
        };

        // Walking away from the camera, the carried item is held in front of
        // the player, hidden behind them except for what sticks out above.
        let item_behind = self.entering_door;
        if item_behind && let Some(item) = &self.item {
            let x = self.bb.get_center().x - item.bb().w * 0.5;
            let (_, y) = self.held_item_pos(item);
            item.draw_at(out, x, y);
        }

        out.sprite(
            Sprite::around(
                "character",
                self.animation_handler.get_atlas_index(),
                &self.bb,
            )
            .flipped(self.dir == Dir::Left && !self.entering_door)
            .with_alpha(alpha),
        );

        if !item_behind && let Some(item) = &self.item {
            let (x, y) = self.held_item_pos(item);
            item.draw_at(out, x, y);
        }

        // Draw the sword as the last step
        if let Some(swing_info) = self.get_swing_info() {
            out.rotated_rect(
                swing_info.pivot.x - 0.05,
                swing_info.pivot.y - 0.15,
                0.1,
                swing_info.length + 0.15,
                swing_info.pivot.x,
                swing_info.pivot.y,
                swing_info.angle_rad,
                [0.5, 0.5, 0.5, 1.0],
            );

            out.rect(
                swing_info.end.x - 0.05,
                swing_info.end.y - 0.05,
                0.1,
                0.1,
                [1.0, 0.5, 0.5, 1.0],
            )
        }
    }

    /// Not while immune after a hit, frozen by a hit of our own, or walking
    /// into the exit door.
    pub fn can_be_hit(&self) -> bool {
        self.immunity_frames == 0 && self.hitstop_ticks == 0 && !self.entering_door
    }

    pub fn got_hit(&mut self, damage: u32) {
        self.health.decrease_by(damage);

        // If no health set to dead
        if self.health.current == 0 {
            self.state = PlayerState::Dead;
        }
        // If we took damage set the immunity frmaes
        if damage > 0 {
            self.immunity_frames = 60;
            self.ticks_since_hurt = Some(0);
        }
    }

    /// Dies at once, through immunity (e.g. on spikes). Like a hit that takes
    /// all the health: the same death, shake and heart pop.
    pub fn kill(&mut self) {
        if !matches!(self.state, PlayerState::Dead) {
            self.got_hit(self.health.current);
        }
    }

    /// Whether the player can land on spikes this tick: not while climbing
    /// (going down a ladder isn't falling), nor when already dead.
    pub fn can_fall_onto_spikes(&self) -> bool {
        !matches!(self.state, PlayerState::OnLadder | PlayerState::Dead)
    }

    /// Whether the player, falling, came down onto `other_bb` from above this
    /// tick. An enemy rising into the player's feet adds to the overlap
    /// (otherwise a slow fall near the top of a jump onto a bat climbing back
    /// up counted as a touch from the side); one moving down doesn't make it
    /// stricter.
    pub fn check_if_could_stomp(&self, other_bb: &BoundingBox) -> bool {
        let closing = self.bb.vy - other_bb.vy.min(0.0);
        self.bb.vy > 0.0 && (self.bb.y + self.bb.h) - other_bb.y < closing * 2.0
    }

    pub fn apply_stomping(&mut self, other_top_y: f32) {
        self.bb.y = other_top_y - self.bb.h - EPS;
        self.bb.vy = -0.12;
    }

    pub fn get_swing_info(&self) -> Option<SwingState> {
        match self.state {
            PlayerState::Swinging {
                total_frames,
                frames_left,
            } => {
                // Swing moves half a circle in total
                let total_rads = std::f32::consts::PI;

                let start_angle = match self.dir {
                    Dir::Left => std::f32::consts::PI * 0.5 - 0.3,
                    Dir::Right => std::f32::consts::PI * 0.5 + 0.3,
                };

                let fraction = match self.dir {
                    Dir::Left => frames_left as f32 / total_frames as f32,
                    Dir::Right => (total_frames - frames_left) as f32 / total_frames as f32,
                };

                let angle_rad = start_angle + fraction * total_rads;

                let dir_move = self.dir.sign() * 0.1;

                let pivot_x = self.bb.x + self.bb.w / 2.0 + dir_move;
                let pivot_y = self.bb.y + self.bb.h / 2.0 + 0.05;

                let length = 0.8;

                // Drawing uses angles weirdly. Adding 1/4 circle to the angle here as hacky fix.
                // libm gives the same result on every platform, unlike f32::cos/sin.
                let end_angle = angle_rad + std::f32::consts::PI / 2.0;
                let end_x = pivot_x + libm::cosf(end_angle) * length;
                let end_y = pivot_y + libm::sinf(end_angle) * length;

                Some(SwingState {
                    angle_rad,
                    pivot: Pos::new(pivot_x, pivot_y),
                    end: Pos::new(end_x, end_y),
                    length,
                })
            }
            _ => None,
        }
    }

    /// Where (the player's x, y) the player on a ladder can step off it
    /// towards `dir`: onto a platform on the ladder near the feet, or onto
    /// ground beside it (with room to stand), moved sideways to stand on its
    /// edge by a pixel.
    fn ladder_step_off_pos(&self, dir: Dir, map: &dyn MapLike) -> Option<(f32, f32)> {
        let feet = self.bb.y + self.bb.h;
        let ground_ty = feet.round() as i32;
        if (feet - ground_ty as f32).abs() > LADDER_STEP_OFF {
            return None;
        }
        let ladder_tx = (self.bb.x + self.bb.w * 0.5).floor() as i32;
        let x = if map.is_platform_at(ladder_tx, ground_ty) {
            self.bb.x
        } else {
            let side_tx = match dir {
                Dir::Left => ladder_tx - 1,
                Dir::Right => ladder_tx + 1,
            };
            let ground_beside =
                map.is_solid_at_tile(side_tx, ground_ty) || map.is_platform_at(side_tx, ground_ty);
            if !ground_beside || map.is_solid_at_tile(side_tx, ground_ty - 1) {
                return None;
            }
            let px = 1.0 / TILE_SIZE;
            match dir {
                Dir::Left => self.bb.x.min(ladder_tx as f32 - px),
                Dir::Right => self.bb.x.max(side_tx as f32 + px - self.bb.w),
            }
        };
        let y = ground_ty as f32 - self.bb.h - EPS;
        if map.overlaps_solid(x, y, self.bb.w, self.bb.h) {
            return None;
        }
        Some((x, y))
    }

    fn handle_normal(
        &mut self,
        input: &InputState,
        map: &dyn MapLike,
        ctx: &mut UpdateCtx,
    ) -> Vec<PlayerUpdateResult> {
        let mut update_results = vec![];

        let pressing_left = input.left && !input.right;
        let pressing_right = input.right && !input.left;

        if pressing_left {
            self.bb.vx = (-self.max_speed).max(self.bb.vx - 0.02);

            match self.state {
                PlayerState::Swinging { .. } => {}
                _ => {
                    self.dir = Dir::Left;
                }
            }
        } else if pressing_right {
            self.bb.vx = self.max_speed.min(self.bb.vx + 0.02);

            match self.state {
                PlayerState::Swinging { .. } => {}
                _ => {
                    self.dir = Dir::Right;
                }
            }
        } else {
            // Ground and air friction
            if !(-0.002..=0.002).contains(&self.bb.vx) {
                self.bb.vx = self.bb.vx - self.bb.vx * 0.3;
            } else {
                self.bb.vx = 0.0;
            }
        }

        if self.on_ground {
            self.safe_edge_frames = 4;
        } else if self.safe_edge_frames > 0 {
            self.safe_edge_frames -= 1;
        }

        // 1. Want to jump 2. Not trying to go down ledge 3. Can jump
        if input.jump_pressed && !input.down && (self.on_ground || self.safe_edge_frames > 0) {
            ctx.sound.play(Sound::Jump);
            self.safe_edge_frames = 0;
            // Holding jump keeps rising for up to this many more frames. It is only
            // granted when a jump starts, so holding jump never re-jumps on landing.
            self.max_jump_frames = 10;
            self.bb.vy = -0.125;
        } else if input.jump_held && !input.down && self.max_jump_frames > 0 {
            self.max_jump_frames -= 1;
            self.bb.vy = -0.125;
        } else {
            self.max_jump_frames = 0; // if no input.jump reset to 0
        }

        // Want to swing / throw / leave item / pick up item
        if input.swing_pressed
            && let PlayerState::Normal = self.state
        {
            let some_item: Option<Item> = self.item.take();
            if let Some(mut item) = some_item {
                if input.down {
                    if self.on_ground {
                        let (x, y) = self.drop_position(&item, map);
                        item.set_xyv(x, y, self.dir.sign() * DROP_FORWARD_VX, 0.0);
                    } else {
                        // Throw item downwards
                        ctx.sound.play(Sound::Throw);
                        let push = item.item_type().push_factor();
                        let inherit = item.item_type().inherit_factor();
                        item.set_xyv(
                            self.bb.x,
                            self.bb.y,
                            self.bb.vx * inherit + self.dir.sign() * 0.1 * push,
                            self.bb.vy * inherit + 0.05 * push,
                        )
                    }
                } else {
                    // Throw item (light items faster, heavy ones slower)
                    ctx.sound.play(Sound::Throw);
                    let push = item.item_type().push_factor();
                    let inherit = item.item_type().inherit_factor();
                    let (throw_vx, throw_vy) = if input.up { (0.1, -0.2) } else { (0.15, -0.05) };
                    let forward = self.dir.sign();
                    item.set_xyv(
                        // TODO: Should set the projectiles center and not the corner here?
                        self.bb.x + 5.0 / TILE_SIZE - item.bb().w / 2.0,
                        self.bb.y + 5.0 / TILE_SIZE - item.bb().h / 2.0,
                        self.bb.vx * inherit + forward * throw_vx * push,
                        self.bb.vy * inherit + throw_vy * push,
                    );
                }
                update_results.push(PlayerUpdateResult::AddItem { item });
            } else if input.down {
                // Pick up
                update_results.push(PlayerUpdateResult::PickUpItem);
            } else {
                // Swing
                ctx.sound.play(Sound::Swing);
                self.swing_was_blocked = false;
                self.swing_count += 1;
                // The swing state stays for one more tick after frames_left hits 0.
                self.state = PlayerState::Swinging {
                    total_frames: SWING_TICKS - 1,
                    frames_left: SWING_TICKS - 1,
                };
            }
        }

        let res = integrate_kinematic(map, &self.bb, true);
        let mut new_bb = res.new_bb;
        let mut on_ground = res.on_bottom;

        let could_ladder = map.is_ladder_at(
            (new_bb.x + new_bb.w * 0.5).floor() as i32,
            (new_bb.y + new_bb.h * 0.5).floor() as i32,
        );

        // A jump off a ladder may grab it again once falling, which lets a
        // straight jump with Up held catch the ladder on the way down.
        if !could_ladder || !(input.up || input.down) || (!res.on_bottom && res.new_bb.vy > 0.0) {
            self.ladder_grab_blocked = false;
        }

        if could_ladder
            && !self.ladder_grab_blocked
            && (input.up || input.down)
            && !(input.down && res.on_bottom)
        {
            self.state = PlayerState::OnLadder;
            let middle_tx = (new_bb.x + new_bb.w * 0.5).floor() as i32;
            self.bb.x = (middle_tx as f32 + 0.5) - self.bb.w * 0.5;
            self.bb.vx = 0.0;

            return update_results;
        }

        if !(input.down && input.jump_pressed) {
            on_ground |= check_and_snap_platforms(&self.bb, &mut new_bb, map);
        }

        if self.bb.vy > 0.0 && (pressing_left || pressing_right) {
            let dir: Dir = if pressing_right {
                Dir::Right
            } else {
                Dir::Left
            };
            if let Some(hang_pos) = check_and_snap_hang(&self.bb, &new_bb, map, dir) {
                self.state = PlayerState::Hanging { pos: hang_pos };
                self.dir = dir;
                self.bb.vy = 0.0;
                self.on_ground = false;
                return update_results;
            }
        }

        self.bb = new_bb;
        self.on_ground = on_ground;

        if self.on_ground {
            if pressing_right || pressing_left {
                self.animation_handler
                    .set_state(PlayerAnimationState::Walking);
            } else if input.down {
                self.animation_handler
                    .set_state(PlayerAnimationState::Crouching);
            } else {
                self.animation_handler
                    .set_state(PlayerAnimationState::Standing);
            }
        } else if pressing_right || pressing_left {
            self.animation_handler
                .set_state(PlayerAnimationState::JumpingSide);
        } else {
            self.animation_handler
                .set_state(PlayerAnimationState::JumpingDown);
        }

        update_results
    }

    pub fn update(
        &mut self,
        input: &InputState,
        map: &dyn MapLike,
        ctx: &mut UpdateCtx,
    ) -> Vec<PlayerUpdateResult> {
        let mut update_results = vec![];
        let was_on_ground = self.on_ground;
        let fall_speed = self.bb.vy;

        let mut increment_frame = true;
        self.immunity_frames = self.immunity_frames.saturating_sub(1);

        match &self.state {
            PlayerState::Hanging { pos, .. } => {
                self.bb.x = pos.x;
                self.bb.y = pos.y;
                self.bb.vy = 0.0;
                self.bb.vx = 0.0;
                self.on_ground = false;

                if input.jump_pressed {
                    self.state = PlayerState::Normal;
                    if input.down {
                        self.bb.vy = 0.0;
                    } else {
                        ctx.sound.play(Sound::Jump);
                        self.bb.vy = -0.12;
                    }
                }
                self.animation_handler
                    .set_state(PlayerAnimationState::Hanging);
            }
            PlayerState::Swinging {
                total_frames,
                frames_left,
            } => {
                if *frames_left > 0 {
                    self.state = PlayerState::Swinging {
                        total_frames: *total_frames,
                        frames_left: frames_left - 1,
                    };
                } else {
                    self.state = PlayerState::Normal;
                }

                update_results.append(&mut self.handle_normal(input, map, ctx));
            }
            PlayerState::Dead => {
                let res = integrate_kinematic(map, &self.bb, true);
                self.bb = res.new_bb;
                self.on_ground = res.on_bottom;

                self.animation_handler
                    .set_state(PlayerAnimationState::Dying)
            }

            PlayerState::Normal => {
                update_results.append(&mut self.handle_normal(input, map, ctx));
            }
            PlayerState::OnLadder => {
                self.animation_handler
                    .set_state(PlayerAnimationState::Laddering);
                if input.jump_pressed {
                    ctx.sound.play(Sound::Jump);
                    self.state = PlayerState::Normal;
                    self.ladder_grab_blocked = true;
                    self.bb.vy = -0.125;
                    self.bb.y += 0.05;
                    return update_results;
                }

                let sideways = match (input.left, input.right) {
                    (true, false) => Some(Dir::Left),
                    (false, true) => Some(Dir::Right),
                    _ => None,
                };
                if let Some(dir) = sideways
                    && let Some((x, y)) = self.ladder_step_off_pos(dir, map)
                {
                    self.state = PlayerState::Normal;
                    self.ladder_grab_blocked = true;
                    self.dir = dir;
                    self.bb.x = x;
                    self.bb.y = y;
                    self.bb.vy = 0.0;
                    self.on_ground = true;
                    return update_results;
                }

                let middle_tx = (self.bb.x + self.bb.w * 0.5).floor() as i32;
                let head_ty = (self.bb.y).floor() as i32;
                let ladder_at_head = map.is_ladder_at(middle_tx, head_ty);
                let ladder_at_below = map.is_ladder_at(middle_tx, head_ty + 1);

                if input.up && !input.down {
                    if ladder_at_head {
                        self.bb.vy = -self.max_speed;
                    } else {
                        self.bb.vy = 0.0;
                        return update_results;
                    }
                } else if input.down && !input.up {
                    self.bb.vy = self.max_speed;
                    let feet_y = self.bb.y + self.bb.h;
                    if map.is_solid_at_tile(middle_tx, feet_y.floor() as i32)
                        || (!ladder_at_head && !ladder_at_below)
                    {
                        self.state = PlayerState::Normal;
                        self.on_ground = true;
                        self.bb.vy = 0.0;
                        self.bb.y = feet_y.floor() - self.bb.h - 0.0001;
                        return update_results;
                    }
                } else {
                    self.bb.vy = 0.0;
                    increment_frame = false;
                }
                let new_y = self.bb.y + self.bb.vy;

                self.bb.y = new_y;
            }
        }

        if increment_frame {
            self.animation_handler.increment_frame();
        }

        // Dust when landing after a long fall.
        if !was_on_ground && self.on_ground && fall_speed >= LANDING_DUST_MIN_VY {
            update_results.push(PlayerUpdateResult::Effect(Effect::LandingDust {
                x: self.bb.x + self.bb.w * 0.5,
                y: self.bb.y + self.bb.h,
                speed: fall_speed,
            }));
        }

        update_results
    }
}
