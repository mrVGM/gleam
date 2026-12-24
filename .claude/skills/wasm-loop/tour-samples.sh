#!/bin/sh
# Download the Gleam language tour and print every lesson's sample code as:
#
#   ===== Lesson title
#   <code>
#
# Usage: sh tour-samples.sh > samples.txt
set -eu

curl -fsSL --max-time 60 https://tour.gleam.run/everything/ | perl -0777 -ne '
  while (/lesson-title">([^<]*)<(.*?)(?=lesson-title">|\z)/sg) {
    my ($title, $body) = ($1, $2);
    print "===== $title\n";
    if ($body =~ /lesson-snippet hljs[^>]*><code>(.*?)<\/code>/s) {
      my $code = $1;
      $code =~ s/<[^>]+>//g;
      for ($code) {
        s/&lt;/</g; s/&gt;/>/g; s/&quot;/"/g; s/&#0?39;/\x27/g; s/&amp;/&/g;
      }
      print "$code\n";
    }
  }'
