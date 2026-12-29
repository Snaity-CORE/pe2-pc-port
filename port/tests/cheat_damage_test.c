/* clang port/tests/cheat_damage_test.c -o cheat_damage_test.exe */
#include "../../decomp/include/gameplay/cheat_damage.h"
#include <assert.h>
#include <stdint.h>
#include <stdio.h>

static int enabled;
int pc_cheat_one_hit_kill(void) { return enabled; }

static void burst(int initial, int damage, int shots)
{
    int16_t hp = initial;
    int16_t readout = 0;
    for (int i = 0; i < shots; ++i) {
        int hit = pcOneHitDamage(hp, damage);
        assert(hit == (i == 0 ? initial : 0));
        readout += hit;
        hp -= hit;
        assert(hp == 0 && readout == initial);
    }
}

int main(void)
{
    assert(pcOneHitDamage(50, 13 * 4) == 52);
    assert(pcOneHitDamage(0, 37) == 37);
    enabled = 1;
    assert(pcOneHitDamage(-12, 75) == 0);
    assert(pcOneHitDamage(47, 0) == 0);
    assert(pcOneHitDamage(47, -10) == -10);
    burst(50, 3276 * 4, 3);
    burst(3500, 1, 1);
    burst(3500, 3276 * 16, 100);
    for (int hp = 1; hp <= INT16_MAX; ++hp) {
        burst(hp, 1, 3);
        burst(hp, 25 * 4, 30);
        burst(hp, 25 * 10, 3);
    }
    puts("PASS: exact remaining HP, zero follow-ups, critical bursts, blocked hits, healing and cheat off");
    return 0;
}
