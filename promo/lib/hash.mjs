// Frame hashes (spec 18 test 4): the MD5 of every decoded video frame, as ffmpeg's framemd5 muxer
// prints them. Two renders are picture-identical when the lists are equal.
import { execFileSync } from 'node:child_process'

export function frameHashesOf(video) {
  const out = execFileSync('ffmpeg', ['-hide_banner', '-loglevel', 'error', '-i', video, '-map', '0:v:0', '-f', 'framemd5', '-'], {
    encoding: 'utf8',
    maxBuffer: 1 << 28,
  })
  return out
    .split('\n')
    .filter((l) => l !== '' && !l.startsWith('#'))
    .map((l) => l.split(',').pop().trim())
}
