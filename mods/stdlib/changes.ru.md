# 2.7
- Flags.pack() и .unpack() теперь открыты для всех
- Rand.index() и .insert() теперь открыты для всех
- Player.traitType() теперь открыта для всех
- добавлена Util.weakTableRef()
- добавлена Array.uniq()
- убрана случайная зависимость от хуков Адама
- исправлено: Player.addTraits() не учитывала good = false
# 2.6
- Player.addTraits() по умолчанию учитывает несовместимые черты
- добавлена Player.isTraitExcluded()
- добавлены Array.first(), .diff(), .intersect(), .count() и .without()
- добавлена Str.unicodeLen()
# 2.5
- добавлена Str.escapeHTML()
- добавлена Table.pairs()
- добавлена Player.removePermanentInjury()
- добавлены Tile.listAdjacent*()
- добавлена Dev.getTown(_name)
- добавлены Dev.fixCombat*()
- Debug экранирует HTML при записи в журнал, добавлена настройка html
- в Debug добавлена настройка level, чтобы вызывать logInfo, logWarning и logError
- добавлена Debug.trace(), показывает имя_файла:номер_строки in func()
- настройка filter в Debug принимает любую вызываемую функцию
- из Dev.getLocation() и Dev.getTown() убрано слово Nearest (старые имена ещё работают)
- Debug.noop() теперь работает со всеми методами
- Util.deepEq() понимает bool
- добавлены Array.some() и Array.nlargest() (пробные)
# 2.4
- добавлены функции Tile.iterAdjacent*()
- добавлены Debug.logRepr() и .repr()
- исправлена Flags.unpack(), когда ключа нет
- обновлены списки черт: поддержка Legends 19, 'Зверь' теперь ни хорошая, ни плохая черта
# 2.3
- добавлены Table.filter(), .map(), .mapKeys(), .mapValues() и .apply()
- добавлены функции Dev
- добавлена Util.round()
- в настройках Debug.log() и std.debug() можно передать несколько аргументов
- добавлена Array.cat()
- описана Str.split()
- файлы перенесены в scripts/config/, так что всё доступно раньше
- обновлены шаблоны play и bench
- Пробное: добавлены Flags.*
- Пробное: добавлены Iter.chunks() и Iter.toArray()
- Пробное: пробные возможности перечислены в README
