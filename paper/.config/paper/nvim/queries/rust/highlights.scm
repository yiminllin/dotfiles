; extends

((lifetime (identifier) @type)
 (#set! priority 110))

((enum_variant name: (identifier) @type)
 (#set! priority 110))

; Prefer types for PascalCase variants, but leave SCREAMING_SNAKE_CASE constants alone.
((scoped_identifier path: (identifier) @_type name: (identifier) @type)
 (#lua-match? @_type "^[A-Z]")
 (#lua-match? @type "^[A-Z].*[a-z]")
 (#set! priority 110))

((attribute (identifier) @attribute)
 (#set! priority 110))
