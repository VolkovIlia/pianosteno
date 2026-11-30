// Fcitx 5 input method adapter entry point: factory and addon registration.
// The engine implementation lives in engine.cpp / engine_input.cpp.

#include "engine.h"

#include <fcitx/addonfactory.h>
#include <fcitx/addoninstance.h>

using namespace pianosteno_adapter;

class PianoStenoEngineFactory : public fcitx::AddonFactory {
public:
    fcitx::AddonInstance *create(fcitx::AddonManager *manager) override {
        return new PianoStenoEngine(manager->instance());
    }
};


FCITX_ADDON_FACTORY_V2(pianosteno, PianoStenoEngineFactory)
