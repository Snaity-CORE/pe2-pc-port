/* PC: drawing of the scene done through the interface's code. Between
 * pcrt_UiSceneBegin and pcrt_UiSceneEnd, what the interface's files link
 * (pc/ui_layer.h) is left unmarked: it belongs to the scene (figures that
 * follow an enemy, drawn with the text routines), and is enlarged with it
 * in the 16:9 view. Calls nest. */
#ifndef PC_UI_SCENE_H
#define PC_UI_SCENE_H

void pcrt_UiSceneBegin(void);
void pcrt_UiSceneEnd(void);

/* PC: a fade's packet (the stage's fade tile and its draw mode): drawn over
 * the whole picture, the scene and the interface's layer both, so in the
 * 16:9 view it darkens the sides as well as the 4:3 frame. */
void pcrt_FadePrim(void* p);

/* PC: set while the game's own menu (menu_root.c's task: items, options,
 * attachments) is up, from its opening fade to the room's return. The
 * frozen scene behind it is the field's last frame, so the 16:9 view keeps
 * it enlarged and the panels in the 4:3 frame. Defined in main/pc/menu.c. */
extern int gPcGameMenuOpen;

#endif
