variable "region" {
  description = "AWS region for the demo instance."
  type        = string
  default     = "us-east-1"
}

variable "instance_type" {
  description = "EC2 size. t3.micro is enough for the demo; destroy after."
  type        = string
  default     = "t3.micro"
}

variable "my_ip_cidr" {
  description = "Your public IP in CIDR form (e.g., 1.2.3.4/32 from curl -s ifconfig.me). Used for SSH, Prometheus and Grafana. Only 8080 stays public."
  type        = string
  default     = "0.0.0.0/0"
}

variable "docker_image" {
  description = "Container to run. GHCR after Step 6; user_data falls back to building from git."
  type        = string
  default     = "ghcr.io/maxwellalexander1/shardgate:latest"
}
