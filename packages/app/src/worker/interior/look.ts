// SPDX-License-Identifier: MIT
// What the look "As in game" needs of files, which only the worker has: the game's tables and consoles where they stand, the
// screens of a ship with somebody aboard, and the pictures all of these name (core-rs: api/ops/game.rs).
import { questions } from '@drydock-soh/core-rs';
import type { AnswersOf } from './index';

export const lookAnswers: AnswersOf<'gameModels' | 'gameScreens' | 'gamePicture'> = {
  gameModels: (on, a) => questions.gameModels(on.handle, a.commandScreens),
  gameScreens: (_, a) => questions.gameScreens(a.alert, a.damage, a.seconds),
  gamePicture: (_, a) => questions.gamePicture(a.file),
};
