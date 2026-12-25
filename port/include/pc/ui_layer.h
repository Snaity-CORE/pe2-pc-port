/* PC: the interface layer. A file of the game that includes this, after
 * its other headers, has every packet it links into an ordering table
 * marked as part of the interface (text, windows, captions, the HUD): the
 * host's GPU (runtime/gpu/layers.rs) can then draw it apart from the
 * scene, as the 16:9 view does, keeping it whole in a 4:3 frame while the
 * scene is enlarged. Only for drawing fixed to the screen: something that
 * follows a point of the scene belongs to the scene. */
#ifndef PC_UI_LAYER_H
#define PC_UI_LAYER_H

#include "pc/ui_scene.h"

/* Marks the packet at p, just linked, as part of the interface. */
void pcrt_UiPrim(void* p);

#undef addPrim
#define addPrim(ot, p) (setaddr(p, getaddr(ot)), setaddr(ot, p), pcrt_UiPrim(p))
#undef addPrims
#define addPrims(ot, p0, p1) (setaddr(p1, getaddr(ot)), setaddr(ot, p0), pcrt_UiPrims(p0, p1))
#undef AddPrim
#define AddPrim(ot, p) ((AddPrim)((ot), (p)), pcrt_UiPrim(p))

/* Marks the chain of packets from p0 to p1 (addPrims). */
void pcrt_UiPrims(void* p0, void* p1);

/* Takes the mark off the packet at p: in a file of the interface, a packet
 * that belongs to the scene after all (something placed in the world). */
void pcrt_ScenePrim(void* p);

#endif
