#!/usr/bin/perl
use strict;
use warnings;

my $config = '/etc/web-1.conf';
my %options = (retries => 3, timeout => 30, verbose => 0);

sub fetch_page {
    my ($url, $agent) = @_;
    my $response = $agent->get($url);
    unless ($response->{success}) {
        die "error: cannot fetch $url\n";
    }
    return $response->{body};
}

for my $host (qw(web-1 db-1)) {
    eval {
        my $body = fetch_page("https://example.com/$host", $agent);
        print "ok: $host\n";
    };
    if ($@) {
        warn "warning: $host failed\n";
    }
}

my @lines = grep { /error/i } split /\n/, $body;
printf "%d lines, %d errors\n", scalar(@lines), scalar(@lines);
