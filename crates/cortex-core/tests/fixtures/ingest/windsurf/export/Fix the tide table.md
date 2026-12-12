# Fix the tide table

## User

The tide table shows yesterday's low water for today. Why?

## Cascade

The lookup uses the local date but the rows are keyed in UTC. After 23:00 UTC the key is one day behind.

```rust
// ## User  (a marker inside code is not a speaker change)
let key = now_utc.date();
```

### Summary

Key the lookup by the UTC date.

## User

Great, that fixed it.

## Cascade

Good. I also added a test for the hour before midnight.
