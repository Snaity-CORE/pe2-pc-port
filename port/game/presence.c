/* Compiled as a game unit so these reads use the game's own types and
 * relocated globals. Called on the game thread by discord.rs. */
#include "common.h"
#include "main/display.h"
#include "main/mc.h"
#include "main/session.h"
#include "main/wipsys.h"

typedef struct {
    s32 stage, area, exp, bp;
    s32 hp, max_hp, mp, max_mp;
    s32 mode, clears;
} PcPresence;

void pc_presence_snapshot(PcPresence* out)
{
    if (!gGameSession || gDisplayState.gameMode != DISPLAY_GAME_ACTIVE ||
        !gDisplayState.gameRunning || gDisplayState.demoScene != DISPLAY_DEMO_NONE) {
        *out = (PcPresence){0};
        return;
    }
    *out = (PcPresence){
        gGameSession->location.stage, gGameSession->location.area,
        gPlayerStatus.exp, gPlayerStatus.bp,
        gPlayerStatus.hp, gPlayerStatus.hpMax, gPlayerStatus.mp, gPlayerStatus.mpMax,
        gMcSaveData[MEMORY_CARD_SAVE_LIVE].state.gameMode,
        gMcSaveData[MEMORY_CARD_SAVE_LIVE].state.clearCount,
    };
}
